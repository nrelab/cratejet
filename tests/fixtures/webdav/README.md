# sccache WebDAV fixtures (CJ-0002)

Captured 2026-11-29 from real **sccache v0.19.0** traffic (opendal WebDAV
backend) against a live CrateJet server, via `scripts/capture_webdav.py`
through `scripts/package_webdav_fixtures.py`.

## Contents

- `NNNN_<METHOD>_<path>/request.txt` — request line + headers.
  `Authorization` values are replaced with `<redacted>`.
- `request.bin` / `response.bin` — raw bodies, present only when ≤ 8 KiB
  (e.g. the `.sccache_check` probe). Larger bodies are described by
  `meta.json` (`*_bytes`, `*_sha256`).
- `response.txt` — status line + headers.
- `meta.json` — method, path, body sizes and SHA-256 digests.
- `INDEX.json` — exchange/method counts.

## Notes

- Methods observed from the pinned client: `GET`, `PUT`, `PROPFIND`.
  `MKCOL` on trailing-slash collection paths was observed in earlier manual
  runs (see `docs/protocol-compatibility.md`) but not in this capture;
  `HEAD`, `DELETE`, `OPTIONS` are implemented but unused by sccache v0.19.0.
- 5 exchanges that received `500` responses were excluded: they recorded a
  since-fixed server bug (`SQLITE_BUSY` under concurrent `put_mapping`),
  not client behavior. See git history for details.
- Object keys are sccache content-sharded paths
  (`<endpoint>/<ns>/<aa>/<bb>/<64-hex>`); treat them as opaque.
