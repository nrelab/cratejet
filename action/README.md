# GitHub Action scaffold

This directory defines the planned JavaScript Action interface. It is **not publishable yet**: binary installation, checksum/provenance verification, environment wiring, post-step statistics, and cross-platform integration tests are tracked in `TODO.md` (CJ-0501 through CJ-0506).

## Runtime contract

Use GitHub Actions `node24` for both Linux and macOS jobs. The Action installs a native sccache binary for the runner OS/architecture; the build then runs natively. Docker is only a Linux server packaging option.

## Planned inputs

- `endpoint` (required): HTTPS CrateJet endpoint.
- `token` (required for private cache): bearer token from repository/environment secret.
- `namespace` (optional): repository/branch namespace.
- `sccache-version` (required once installer is implemented): pinned release.
- `local-cache-size` (optional): local disk cache limit.
- `read-only` (optional): configure remote WebDAV reads only.
- `disable-incremental` (optional): explicitly opt into `CARGO_INCREMENTAL=0`.

Never set `SCCACHE_BASEDIRS` automatically; path normalization changes cache-key equivalence and must be opt-in.
