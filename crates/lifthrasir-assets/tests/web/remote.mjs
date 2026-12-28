/** Run against two loopback origins with a disposable TLS certificate and browser profile. */
import {chromium} from 'playwright-core';
import {createServer} from 'node:https';
import {readFileSync} from 'node:fs';
import {once} from 'node:events';
import assert from 'node:assert/strict';

const tls = {key:readFileSync('key.pem'), cert:readFileSync('cert.pem')};
let outage = false;
const requests = [];
const client = 'https://127.0.0.1:18443';

/** Only serve generated fixture files within the selected root. */
function serve(root, req, res) {
    const path = req.url;
    if (!/^\/[A-Za-z0-9_./-]+$/.test(path) || path.includes('..')) return res.writeHead(400).end();
    const type = path.endsWith('.html') ? 'text/html' : path.endsWith('.js') ? 'text/javascript' : path.endsWith('.wasm') ? 'application/wasm' : 'application/octet-stream';
    try {
        const bytes = readFileSync(root + path);
        res.writeHead(200, {'Content-Type': type, 'Cache-Control':'no-store'}).end(bytes);
    } catch { res.writeHead(404).end(); }
}

const host = createServer(tls, (req,res) => serve('host',req,res));
const origin = createServer(tls, (req,res) => {
    if (req.headers.origin !== client) return res.writeHead(403).end();
    res.setHeader('Access-Control-Allow-Origin',client);
    res.setHeader('Access-Control-Expose-Headers','ETag, Content-Encoding');
    res.setHeader('Access-Control-Allow-Headers','If-None-Match');
    res.setHeader('Access-Control-Allow-Methods','GET');
    if (req.method === 'OPTIONS') return res.writeHead(204).end();
    const pointer = req.url === '/latest.json';
    const tag = '"fixture"';
    if (pointer) res.setHeader('ETag', tag);
    const status = pointer && outage ? 503 : pointer && req.headers['if-none-match'] === tag ? 304 : 200;
    requests.push(`${req.url.split('/')[1]}:${status}`);
    if (status !== 200) return res.writeHead(status).end();
    serve('release',req,res);
});

/** Verify byte identity, actual revalidation, eviction and a failed warm launch. */
async function browser_remote_round_trip(browser) {
    const page = await browser.newPage({ignoreHTTPSErrors:true});
    page.on('console',message => { if (message.type() === 'error') console.error(message.text().slice(0,200)); });
    await page.goto(client+'/remote.html#evict');
    for (const [phase, expected] of [
        ['cold',['latest.json:200','releases:200','indexes:200','objects:200']],
        ['evicted',['latest.json:304','objects:200']],
        ['warm',['latest.json:304']],
        ['outage',Array(3).fill('latest.json:503')],
    ]) {
        outage = phase === 'outage';
        if (phase !== 'cold') await page.reload();
        const result = await page.locator('#status[data-done]').textContent({timeout:15000});
        console.log(phase,requests,result);
        if (outage) assert.match(result,/Failed: .*latest\.json.*503/);
        else assert.equal(result,'signed web fixture');
        assert.deepEqual(requests.splice(0),expected);
        if (phase === 'cold') await page.evaluate(() => history.replaceState(null,'','/remote.html'));
    }
}

const browser = await chromium.launch({executablePath:process.env.BROWSER});
try {
    await Promise.all([once(host.listen(18443,'127.0.0.1'),'listening'),once(origin.listen(18444,'127.0.0.1'),'listening')]);
    console.log('browser_remote_round_trip', browser.version());
    await browser_remote_round_trip(browser);
} finally {
    await browser.close();
    host.close(); origin.close();
}
