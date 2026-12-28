# Publishing an asset release

Only distribute files you have permission to publish. Work from a prepared pak, not a GRF or an unconverted map. Keep each channel in its own local output directory. Neither command uploads anything.

## Policy and keys

Use a dedicated Ed25519 signing key. Keep the 32-byte raw private seed outside the pak, repository and output tree, readable only by the publishing account. Provision the matching 32-byte raw public key and channel independently with the client. Never use either file as game-server trust material.

Example `policy.toml` for a small test archive:

```toml
allow = ["ui/login", "fonts/main"]
bootstrap = ["ui/login", "fonts/main"]
trust_paths = ["data/private/anchor"]
```

Use normalized file paths. A trailing slash authorizes an entire directory. List every private trust path even when outside `config/`. Configuration, trust material, internal metadata and raw conversion inputs are excluded. List the exact login dependencies from a cold login trace, including catalogs, UI and fonts. Do not bootstrap an entire retail subtree. The publisher adds `ron/hair_paths.ron` automatically. Do not put that file in the source pak.

## Stage and verify locally

With that policy and a pak containing the two named files, run from the workspace root:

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
