/** Browser primitives for the single-threaded WASM host. */
export function base(root) {
    const u = new URL(root);
    if (u.protocol !== 'https:' || u.username || u.password || /[?#]/.test(u.href)) {
        throw new Error('invalid publication root');
    }
    return u.href.replace(/\/*$/, '/');
}

export const delay = ms => new Promise(resolve => setTimeout(resolve, ms));

/** Never let the browser HTTP cache answer pointer revalidation on its own. */
export async function download(url, pointer, limit, tag) {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 60000);
    try {
        const response = await fetch(url, {
            credentials: 'omit', redirect: 'error', signal: controller.signal,
            cache: pointer ? 'no-store' : 'default',
            headers: tag ? {'If-None-Match': tag} : {},
        });
        const result = [response.status, response.headers.get('etag'), new Uint8Array()];
        if (response.status !== 200 || !response.body) return result;
        const encoding = response.headers.get('content-encoding');
        if (encoding && encoding.toLowerCase() !== 'identity') throw 'transformed response';
        const reader = response.body.getReader();
        const chunks = [];
        let size = 0;
        for (;;) {
            const {done, value} = await reader.read();
            if (done) break;
            size += value.length;
            if (size > limit) throw 'response exceeds byte limit';
            chunks.push(value);
        }
        const bytes = new Uint8Array(size);
        let offset = 0;
        for (const chunk of chunks) {
            bytes.set(chunk, offset);
            offset += chunk.length;
        }
        result[2] = bytes;
        return result;
    } finally {
        clearTimeout(timer);
        controller.abort();
    }
}

const caches = new Map();
let next = 0;

/** Wrap an IndexedDB request, not the transaction's commit. */
function request(r) {
    return new Promise((resolve, reject) => {
        r.onsuccess = () => resolve(r.result);
        r.onerror = () => reject(r.error);
    });
}

/** Keep large values out of the LRU index and sequence history. */
export async function open(name, budget, memory) {
    if (!navigator.locks) throw new Error('Web Locks required');
    const r = indexedDB.open(name, 1);
    r.onupgradeneeded = () => {
        for (const table of ['heads', 'data', 'usage']) r.result.createObjectStore(table);
        r.result.createObjectStore('sizes').createIndex('lru', 'used');
    };
    const db = await request(r);
    const handle = ++next;
    caches.set(handle, {db, budget, memory, pins: new Map(), ram: new Map()});
    return handle;
}

export function close(handle) {
    const cache = caches.get(handle);
    for (const pin of cache.pins.values()) pin.release();
    cache.db.close();
    caches.delete(handle);
}

/** Await commit, including quota errors delivered after a successful put request. */
async function transaction(db, tables, run) {
    const tx = db.transaction(tables, 'readwrite', {durability: 'strict'});
    const committed = new Promise((resolve, reject) => {
        tx.oncomplete = resolve;
        tx.onabort = () => reject(tx.error);
    });
    try {
        const value = await run(...tables.map(name => tx.objectStore(name)));
        await committed;
        return value;
    } catch (e) {
        try { tx.abort(); } catch { /* Already aborted. */ }
        await committed.catch(() => {});
        throw e;
    }
}

/** Shared locks disappear on tab close, unlike persistent reference counts. */
async function pin(cache, name) {
    const held = cache.pins.get(name);
    if (held) { held.refs++; return; }
    await new Promise((ready, reject) => {
        navigator.locks.request(name, {mode: 'shared'}, () => new Promise(release => {
            cache.pins.set(name, {refs: 1, release});
            ready();
        })).catch(reject);
    });
}

/** The scope lock prevents a new pin between this snapshot and eviction. */
async function blobs(cache, op, key, value, pinned) {
    return transaction(cache.db, ['data', 'sizes', 'usage'], async (data, sizes, usage) => {
        const state = await request(usage.get(0)) ?? {bytes: 0, tick: 0};
        const row = await request(sizes.get(key));
        if (op === 'read') {
            if (!row || row.size > value) return;
            sizes.put({...row, used: ++state.tick}, key);
            usage.put(state, 0);
            return request(data.get(key));
        }
        if (op === 'trim') {
            const victim = await new Promise((resolve, reject) => {
                const scan = sizes.index('lru').openKeyCursor();
                scan.onerror = () => reject(scan.error);
                scan.onsuccess = () => {
                    const cursor = scan.result;
                    if (cursor && pinned(cursor.primaryKey)) cursor.continue();
                    else resolve(cursor?.primaryKey);
                };
            });
            if (!victim) return false;
            key = victim;
            state.bytes -= (await request(sizes.get(key))).size;
        } else if (row) state.bytes -= row.size;
        if (op === 'put') {
            state.bytes += value.length;
            if (state.bytes > cache.budget) throw new DOMException('cache full', 'QuotaExceededError');
            sizes.put({size: value.length, used: ++state.tick}, key);
            data.put(value, key);
        } else {
            data.delete(key);
            sizes.delete(key);
        }
        usage.put(state, 0);
        return true;
    });
}

/** Serialize cache decisions across tabs, never across a fetch. */
export async function apply(handle, op, key, value) {
    const cache = caches.get(handle);
    const {db, ram, pins} = cache;
    if (op === 'head' || op === 'accept') {
        return transaction(db, ['heads'], async heads => {
            const old = await request(heads.get(key));
            if (op === 'head') return old;
            if (old !== value[0]) return false;
            heads.put(value[1], key);
            return true;
        });
    }
    return navigator.locks.request(db.name, async () => {
        const name = db.name + ':' + key;
        if (op === 'pin') return pin(cache, name);
        if (op === 'unpin') {
            const held = pins.get(name);
            if (held && !--held.refs) { held.release(); pins.delete(name); }
            return;
        }
        if (op === 'read') {
            const bytes = ram.get(key);
            if (bytes) return bytes.length <= value ? bytes : undefined;
            return blobs(cache, op, key, value);
        }
        const locks = await navigator.locks.query();
        const pinned = id => locks.held.some(lock => lock.name === db.name + ':' + id);
        if (op === 'evict' && pinned(key)) return false;
        if (op !== 'put') {
            ram.delete(key);
            return blobs(cache, op, key, value);
        }
        while (value.length <= cache.budget) {
            try {
                await blobs(cache, op, key, value);
                ram.delete(key);
                return;
            } catch (e) {
                if (e.name !== 'QuotaExceededError') throw e;
                if (!await blobs(cache, 'trim', key, null, pinned)) break;
            }
        }
        let available = cache.memory;
        for (const [id, bytes] of ram) if (id !== key) available -= bytes.length;
        if (value.length > available) throw new Error('persistent and memory budgets exhausted');
        ram.set(key, value);
    });
}
