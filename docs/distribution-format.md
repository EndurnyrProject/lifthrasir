# Lifthrasir distribution v1

All lengths count bytes. Integers are unsigned little-endian. All digests are 32-byte BLAKE3, lowercase hex in URLs. Paths are relative UTF-8, slash-separated and Unicode lowercase, 1 to 4096 bytes. No empty, `.` or `..` segments, colons, NUL or reserved `.lifthrasir` root. Index the file, not its Bevy label. Reject normalization collisions.

## Signed metadata

Both JSON files use a strict UTF-8 envelope with `version: 1`, `payload` and `signature`. The latter two are standard padded Base64. Verify the 64-byte Ed25519 signature with the installation's public key before parsing the payload. Sign the ASCII context including one terminating NUL followed by the exact decoded payload bytes. Never reserialize before verification.

- `latest.json`: context `lifthrasir/pointer/v1\0`, maximum 16 KiB including envelope. Payload fields: `schema: 1`, `channel` (1 to 128 UTF-8 bytes), positive `sequence`, `issued` and `expires` (Unix seconds, `issued <= now < expires`), `manifest_hash` and `manifest_size` covering the exact signed file.
- `releases/<manifest_hash>.json`: context `lifthrasir/manifest/v1\0`, maximum 4 MiB including envelope. Payload fields: `schema: 1`, `channel`, `content_version` from the pak, `reader: 1`, `bootstrap` (1 to 8192 strictly sorted normalized paths) and `ranges` (1 to 8192 strictly ordered disjoint intervals with `start`, `end`, `hash`, decoded `size` and `transfer_size`). The login configuration is not content. Check each bootstrap path against its actual index before use.

Versions except `content_version` are u32. Sequences, times, lengths and content versions are u64. Reject unknown fields and channels other than the installed channel. Only the publisher feature exposes signing. Before expiry, publish a new pointer with a higher sequence and new validity window, even if the manifest is unchanged. For rollback use a higher sequence pointing at the retained older manifest. Never reuse a sequence for a different payload. Publish immutable files first and the pointer last.

## Object and index files

`objects/<first two digits>/<encoded digest>` holds exact Stored bytes (tag 0) or one dictionary-free Zstd frame (tag 1). The decoded digest identifies reusable content. Each length is at most 256 MiB. Check the transfer length and digest before decoding. Limit the Zstd window to 8 MiB and stop at the declared decoded length plus one byte. Reject short output, excess output, trailing bytes and decoded digest mismatch. Stored requires identical lengths and digests.

`indexes/<encoded digest>.bin.zst` contains one Zstd frame under the same decoding rules, capped at 4 MiB each encoded and decoded. Its digest and lengths come from the manifest. No HTTP content transformation. The decoded layout is:

| Field | Width |
|---|---|
| Magic `LIX1` | 4 |
| Record count (1 to 8192) | u32 |
| For each record: path length, path | u16, that many bytes |
| Decoded digest | 32 |
| Decoded length, transfer length | u64, u64 |
| Codec | u8 |
| Encoded digest | 32 |

No padding or trailing data. Records strictly increase by UTF-8 byte order within the manifest's sorted nonoverlapping `[start,end)` ranges. The publisher uses the first path and the last path followed by NUL (a boundary, never a path). Group contiguous paths by top directory, or by second directory under `data/`. Split above 8192 records or 3 MiB decoded by the first differing path byte, with end-of-string separate. Keep splitting until each group fits.

Golden decoded index for Stored `a` containing `abc` (concatenate hex lines):

```text
4c49583101000000010061
6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85
0300000000000000030000000000000000
6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85
```

Run `cargo test -p lifthrasir-distribution --features publisher --test wire` for interoperability vectors. Publishers use Zstd level 3. Compressor output may change without changing the layout or decoded identity.
