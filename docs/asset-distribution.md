# Publishing an asset release

Only distribute files you have permission to publish. Work from a prepared pak, not a GRF or an unconverted map. Keep each channel in its own local output directory. Neither command uploads anything.

## Policy and keys

Use a dedicated Ed25519 signing key. Keep the 32-byte raw private seed outside the pak, repository and output tree, readable only by the publishing account. Provision the matching 32-byte raw public key and channel independently with the client. Never use either file as game-server trust material.

Example `policy.toml` for desktop login assets. Review these prefixes and add the other assets you have permission to publish, including character sprites and maps.

```toml
allow = ["main_bg.jpg", "fonts/", "ui/", "textures/ui/cursors/", "ron/", "maps/aliases.ron"]
trust_paths = ["data/private/anchor"]
```

Use normalized file paths. A trailing slash authorizes an entire directory. List every private trust path even when outside `config/`. Configuration, trust material, internal metadata and raw conversion inputs are excluded. The publisher adds `ron/hair_paths.ron` automatically. Do not put that file in the source pak.

For desktop releases, omit `bootstrap`. `grf-utils publish` uses the login dependencies traced at build time. It fails if any required file is absent from the pak or denied by policy. A nonempty `bootstrap` array still overrides discovery for custom archives. Remove the old array to pick up login changes automatically.

## Stage and verify locally

With your policy and prepared pak, run from the workspace root:

```sh
cargo run --locked -p grf-utils -- publish \
  --pak prepared.pak --root dist/stable --policy policy.toml \
  --channel stable --sequence 1 --lifetime 604800 \
  --key /secure/publisher.seed
cargo run --locked -p grf-utils -- verify-distribution \
  --root dist/stable --channel stable --public-key /trusted/publisher.pub
```

Lifetime is in seconds from the publisher's clock. Synchronize clocks. Publishing verifies all reachable files and bootstrap references before replacing `latest.json`. A failed run can leave unused immutable files, but does not advance the pointer. The independent verification command needs no pak or private key. See the [v1 format](distribution-format.md) for limits.

## Deploy and renew

1. Upload `objects/`, `indexes/` and `releases/` over HTTPS first. Serve immutable files with long cache lifetimes, without compression or other byte transformations. Support ordinary GET without Range.
2. Check availability from the serving origin. Allow browser CORS for the client origin, GET and conditional requests, including `If-None-Match`. Expose `ETag` and return appropriate validators on 304 responses.
3. Replace `latest.json` last. Require online revalidation on every launch (`Cache-Control: no-cache` with an ETag). Never serve a stale offline pointer from a service worker.
4. Renew before expiration using the same inputs and a higher sequence. For intentional rollback republish the earlier prepared inputs with a new, higher sequence. Keep every immutable artifact reachable by supported pinned sessions until explicitly retired. Never rewind or delete the sequence history. Replace publisher keys only through an independently trusted installation update.

## Desktop startup

Leave `assets/loader.toml` unchanged for Local mode (loose files before archives, no asset HTTP). To stream content without any pak, replace it with:

```toml
[distribution]
mode = "remote"
base_url = "https://cdn.example.org/stable/"
channel = "stable"
public_key = "trusted/publisher.pub"
login = "trusted/login.toml"
cache_dir = "../cache"
budget = 2147483648
```

Distribution paths are relative to the loader. Install the raw public key and `[server]` login configuration separately from published content. Use the existing clientinfo schema. Private CA paths are relative to the login file. Keep these files outside the cache. `budget` limits cached blob bytes. Each launch checks the signed pointer online. Retry repeats preparation without reopening the game. Progress counts encoded bootstrap bytes processed, including cached objects, not network usage.

Build the publisher and desktop client from the same revision. The [login path list](../crates/lifthrasir-data/src/login.rs) holds the `ro://` requests from the startup catalogs, cursors, menu background and login scene. The desktop test `cold_login_paths_are_bootstrapped` traces the real startup and fails when the list is out of date. Both Remote and Hybrid reject releases missing a required bootstrap entry. Hover variants and maps still need publication, but load on demand in Remote mode.

### Complete desktop installation

For Hybrid, set `mode = "hybrid"` in the same `[distribution]` table. No pak is necessary. To reuse an installed pak, optionally append one or more seed tables:

```toml
[[distribution.seeds]]
path = "lifthrasir.pak"
required = false
```

Paths are relative to the loader. A missing required seed blocks startup. `grf-utils index-seed --pak assets/lifthrasir.pak` writes an optional `.pak.idx` beside the archive. Without a matching index, the client builds one under `cache_dir/seeds`. Seed bytes must match a signed content ID and are copied into the installation. Never rewrite a mapped archive in place.

Every launch requires online validation. Hybrid verifies the entire release, including new maps, before login. The cache budget does not limit installed files. Allow space for the prior installation, new objects, partial transfers and metadata. If installation fails, restore connectivity or free space and select Retry. Verified downloads survive retry; the previous installation is not an offline fallback. After activation all reads are local. A damaged installed file requires repair on the next online launch. Local mode never substitutes for failed validation.

## Delivery measurements and bundle decision

**Keep individual objects.** In this fixture, grouping a map with its tile saves one cold GET, but replacing the group for a tile edit transfers 68 KiB instead of 4 KiB. An object fallback avoids that update cost, but the publisher still has to build and retain both representations. The warm run already fetches no objects.

Run `cargo test --locked -p lifthrasir --test delivery_metrics -- --nocapture`. For process peak memory on macOS, build with `cargo test --locked -p lifthrasir --test delivery_metrics --no-run`, then run `/usr/bin/time -l <printed-test-binary> --exact delivery_cost_matrix --nocapture` directly. Do not time Cargo. The median peak RSS of five runs was 20,185,088 bytes (range 20,103,168 to 20,201,472), including the generator and both modes. This is a whole-process high-water mark, not incremental memory per asset.

Each run starts with empty storage, reopens a session with the same storage, changes one tile, then adds a city. The signed origin and Remote cache are in memory. Hybrid writes actual files in a temporary directory. The fixture uses stored bytes with no transport compression, simulated delays or bandwidth limit. GETs and response body bytes include metadata and all requested dependencies, not HTTP headers. Ready means the verified session is available; all means every fixture path was read and checked. Neither measures rendering. Median times in microseconds on the development Mac:

| Launch | GETs | Body bytes | Object GETs / bytes | Remote ready / all | Hybrid ready / all | Hybrid object files |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold | 12 | 251,889 | 5 / 249,856 | 122 / 502 | 53,977 / 54,391 | 5 |
| Warm | 1 | 385 | 0 / 0 | 80 / 274 | 15,673 / 16,188 | 5 |
| Tile change | 4 | 5,811 | 1 / 4,096 | 85 / 283 | 23,211 / 23,589 | 6 |
| New city | 4 | 67,290 | 1 / 65,536 | 79 / 336 | 23,800 / 24,412 | 6 |

Six initial paths share five objects: a 16 KiB bootstrap, 64 KiB map, 4 KiB tile, 32 KiB model and 128 KiB texture with two names. Hybrid retains the old tile for one release. Grouping map and tile, and separately grouping model and texture, would reduce cold object requests from five to three, or total requests from 12 to 10 assuming unchanged metadata. It adds at least 228 KiB of duplicate origin storage if both groups are retained alongside the objects, before framing. Neither the single bootstrap object nor the new city benefits from grouping in this trace.

The separate Chromium loopback trace below transferred 992 body bytes cold, 27 after eviction and zero warm (304). It exercises a single object, not the native workload. Neither trace establishes a CDN latency win. At four concurrent transfers a reduction in request count need not save a round trip. Revisit grouping only with representative map and bootstrap traces on the target network, including patch frequency and retained storage.

## Map delivery checks

`cargo test --locked -p lifthrasir --test asset_delivery` exercises the shared scene lifecycle, including BC textures, against generated signed releases. It needs no game data, window or audio device. This CPU test does not check rendering or gameplay. The separate browser round trip below checks the portable reader, not the map renderer.

For the opt-in native check, first verify an authorized prepared release containing the bootstrap, `maps/aliases.ron`, Prontera GLB and external dependencies. Set `LIFTHRASIR_TEST_ROOT` to its HTTPS publication root, `LIFTHRASIR_TEST_CHANNEL` to its channel and `LIFTHRASIR_TEST_KEY` to the trusted raw public key file. Run `cargo test --locked -p lifthrasir --test asset_delivery prontera_from_prepared_origin -- --ignored --exact`. This uses a temporary cold store and rejects archive requests. It does not publish or convert anything.

## Browser storage and hosting

1. Extract `lifthrasir-<tag>-wasm.zip` and serve the directory containing `index.html` from a trusted HTTPS origin. Keep `snippets/` intact. Serve `.wasm` as `application/wasm` and `.js` as `text/javascript`.
2. In `client.toml`, set `base_url` to the HTTPS directory containing `latest.json`, set `channel` to the signed channel and configure the native login address and TLS identity. `budget` and `memory` are byte limits for the persistent cache and the in-memory reserve.
3. Configure the three [WebTransport routes](../README.md#browser-networking) in `webtransport.toml`. Install the matching raw 32-byte Ed25519 **public** key as `publisher.pub`. Serve all three files beside `index.html` without redirects. Never source them from the asset publisher or put the signing seed on either host.
4. Publish the same login bootstrap as desktop Remote from the matching revision. Browser startup revalidates the signed pointer every launch. A failed check blocks login even with a warm cache. There is no local or pak fallback.

Allow CORS preflight for `If-None-Match` and expose `ETag` and `Content-Encoding` on the distribution origin, including on 304. Do not redirect or apply transport compression. Exclude `latest.json` from service-worker interception: Fetch `no-store` bypasses the HTTP cache, not a controlling worker. Immutable resources can use normal browser caching.

The web backend requires IndexedDB and Web Locks. Each publisher/channel has separate durable history and an LRU byte budget. Application pins last until released or the tab closes. Browser eviction or clearing site data can erase even history. If quota prevents promotion after evicting unpinned entries, a bounded per-backend memory reserve can retain verified bytes. History cannot fall back to memory.

Storage probe on macOS, headless Chromium 147.0.7727.15, temporary profile. Median milliseconds for five sequential replacements and full reads after one warm-up, random `Uint8Array`, strict IndexedDB transaction completion vs OPFS writable stream close and `getFile().arrayBuffer()`. No network, hashing or WASM copies. These are local timings, not browser-wide guarantees.

| MiB | IndexedDB write / read | OPFS write / read |
| --- | --- | --- |
| 1 | 0.4 / 0.5 | 1.0 / 0.5 |
| 16 | 3.5 / 6.4 | 14.0 / 4.9 |
| 64 | 14.1 / 23.1 | 54.2 / 20.4 |

OPFS read large objects slightly faster, but IndexedDB writes were faster and commit binary values with accounting in one transaction. Use IndexedDB only.

To reproduce the two-tab budget test, build `cargo test --locked -p lifthrasir-distribution --target wasm32-unknown-unknown --test web_store --no-run`, then run matching `wasm-bindgen --target web --out-dir <fixture> --out-name web_store <test.wasm>`. Serve just that directory on localhost. Run `node crates/lifthrasir-distribution/tests/web_store.mjs http://localhost:<port>/` with `playwright-core` available and `BROWSER` pointing to Chromium. The test constrains the backend budget, not the user's browser-wide quota.

## Browser round trip

This test runs the registered Bevy `ro://` reader, not the game or renderer. Use an installed Chromium (`BROWSER` is its executable), Node, OpenSSL, the Rust `wasm32-unknown-unknown` target and `wasm-bindgen-cli` matching Cargo.lock (0.2.131). From the repository root:

```sh
d=$(mktemp -d)
cargo run --locked -p lifthrasir-assets --example remote_web -- "$d/release"
cargo build --locked -p lifthrasir-assets --example remote_web --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir "$d/host" target/wasm32-unknown-unknown/debug/examples/remote_web.wasm
cp crates/lifthrasir-assets/tests/web/remote.html "$d/host/"
cp crates/lifthrasir-assets/tests/web/remote.mjs "$d/"
(cd "$d" && npm install --ignore-scripts playwright-core@1.66.1 &&
 openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost -keyout key.pem -out cert.pem &&
 node remote.mjs)
```

The fixture expires after one hour. Discard the temporary directory after the run. Only the disposable Playwright context accepts the self-signed loopback certificate. The app (18443) and content (18444) use separate HTTPS origins. The fixture key is public test material, never use it for publishing.

Observed in Chromium 147.0.7727.15 with the HTTP cache disabled by response headers: cold launch made four GETs (pointer, manifest, index, object). Evicting the decoded entry produced a conditional pointer 304 and one object GET. Warm reload made just the conditional pointer GET (304). All three returned `signed web fixture`. With the pointer unavailable the host stopped after three 503s, reporting `fixture/latest.json: transient delivery failure: latest.json: HTTP 503`. No stale session was activated.
