---
name: github-actions-cross-platform
description: Build a secure Node 24 GitHub Action for Linux and macOS runners.
---

# GitHub Actions cross-platform integration


## Platform model
- JavaScript Action runtime: Node 24 on Linux and macOS.
- Client binary: native sccache binary selected by runner OS/architecture.
- Server deployment: Docker Linux image or native Linux/macOS server binary.
- Do not use Docker container actions on macOS runners.

## Installer requirements
- Pin exact sccache version.
- Map `runner.os`/`process.arch` to explicit supported release assets.
- Verify SHA-256 and trusted release provenance before execution.
- Fail closed for unsupported architectures.
- Avoid shell interpolation of untrusted inputs.
- Add binary to PATH using GitHub's environment files.

## Environment
Configure `RUSTC_WRAPPER=sccache`, the `disk,webdav` chain, local dir/size, endpoint, key prefix, token, and optional read-only mode. Never echo tokens. Do not automatically change Cargo incremental settings or `SCCACHE_BASEDIRS`; expose explicit opt-in inputs.

## Fork PR rules
No private write token in untrusted fork workflows. Validate behavior for absent secrets. Use read-only tokens only where artifact disclosure is acceptable.

## Tests
Unit-test platform mapping, download verification, input validation, environment-file escaping, missing credentials, read-only behavior, and post-step stats. Run smoke tests on Ubuntu and macOS.
