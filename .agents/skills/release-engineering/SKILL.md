---
name: release-engineering
description: Prepare reproducible binaries, Linux Docker images, Action releases, and safe rollout.
---

# CrateJet release engineering


## Release checklist
- All v1 Definition of Done tasks are evidenced.
- Cargo format/Clippy/tests and protocol E2E pass.
- Linux AMD64/ARM64 Docker images built and smoke-tested.
- Native Linux/macOS binaries run on target platforms.
- sccache version compatibility matrix updated.
- SBOM, checksums, provenance/attestations generated.
- Secrets and signing keys protected; no build credentials in artifacts.
- Action uses Node 24 and has platform integration tests.
- Immutable version tags and changelog are published.
- Rollback and data-backup/restore steps documented.

## Platform truth
Docker server images are Linux containers. macOS GitHub Actions execute the Node Action and native client. Never advertise a Docker container action on macOS.

## Output
Release manifest, checksums, SBOM, release notes, compatibility matrix, deployment instructions, known limitations.
