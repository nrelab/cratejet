# sccache version pin and upgrade policy

## Pinned version

| Item | Value |
|---|---|
| sccache release | `v0.19.0` |
| Pinned on | 2026-11-29 |
| Release date | 2026-10-24 |
| Source | https://github.com/mozilla/sccache/releases/tag/v0.19.0 |

The Action's `sccache-version` input and release automation must use this exact
version. Do not float to `latest` or unpinned ranges: CrateJet's WebDAV
compatibility contract is verified against one specific client build.

`v0.19.0` was selected over the newer `v0.20.x` line because it is the newest
release older than seven days at pin time. Re-evaluate on the next protocol or
Action change.

## Upgrade policy

1. **Trigger:** a sccache upgrade is proposed only via an explicit task/PR;
   never as a drive-by dependency bump.
2. **Evidence required before merge:**
   - Download the candidate release binaries for every supported platform
     (Linux x86_64, Linux aarch64, macOS x86_64, macOS aarch64).
   - Verify release checksums/signatures from the upstream release assets.
   - Capture sanitized WebDAV traffic against the CrateJet test server and
     diff it against the `v0.19.0` fixtures in `tests/fixtures/webdav/`.
   - Run the cold-build/warm-build integration test (CJ-0401) with the new
     binary.
3. **Compatibility contract:** if observed methods, paths, headers, or status
   expectations change, update `docs/protocol-compatibility.md` and this file
   in the same commit, and re-run the protocol fixture suite.
4. **Rollback:** the previous pin remains documented here; reverting is a
   single-file change plus re-running the fixture suite.

## Where the pin lives

- `action/action.yml` — `sccache-version` input (required, no default that can
  drift).
- `action/index.js` — validates the input is an exact `vX.Y.Z` tag before
  downloading assets.
- CI protocol tests — download the pinned binary rather than `latest`.
