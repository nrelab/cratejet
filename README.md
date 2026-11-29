# CrateJet

**A self-hosted remote compilation cache for Cargo and GitHub Actions.**

CrateJet is designed to let compatible Linux and macOS CI runners reuse Rust compiler artifacts through a shared remote cache. The first release uses the existing [`sccache`](https://github.com/mozilla/sccache) compiler wrapper and a WebDAV-compatible CrateJet server. A purpose-built compiler client is a post-v1 optimization, not an MVP dependency.

> **Project status: pre-alpha scaffold.** This repository contains the initial workspace, architecture, agent instructions, skills, prompts, plans, and CI scaffolding. The server is not yet a production cache and the GitHub Action is not yet ready to publish. See [`TODO.md`](TODO.md) for the source of truth.

## Product principles

1. **Correctness before hit rate.** Never return an artifact unless its key, namespace, and stored bytes are valid.
2. **Use sccache's cache-key logic.** CrateJet stores and serves objects; it does not invent compiler cache keys in v1.
3. **Bounded resource use.** Stream large objects, cap request sizes and concurrency, and make storage quota/GC behavior explicit.
4. **Secure by default.** No anonymous write access, no cross-tenant lookup, no fork-PR secrets, no credentials in logs.
5. **Cross-platform clients, Linux-first container deployment.** The GitHub Action is a Node.js action on both Linux and macOS. Docker container actions run on Linux; do not describe Docker as the macOS runner execution path.
6. **Measure before claiming speed.** Publish reproducible benchmark methodology and results, not unsupported percentages.

## Architecture at a glance

```text
GitHub Actions: Linux / macOS
        |
        v
Node 24 CrateJet Action (setup + stats)
        |
        v
sccache (RUSTC_WRAPPER)
   |                 |
   v                 v
L1 local disk     L2 remote WebDAV
                       |
                       v
             CrateJet Server (Rust)
             Axum + Tokio + Tower
                       |
             +---------+---------+
             |                   |
       SQLite metadata    Content-addressed blobs
                           Filesystem (v1)
                           S3/R2 (future)
```

L1 is local to a runner. L2 is the shared CrateJet server. Linux and macOS artifact compatibility is determined by sccache's compiler key and build environment; the server must not merge namespaces to force cross-platform reuse.

## Repository map

| Path | Purpose |
|---|---|
| `crates/` | Rust workspace crates |
| `.agents/skills/` | Reusable project skills (canonical copies) |
| `.github/agents/` | GitHub Copilot specialist agents |
| `.claude/agents/` | Claude Code specialist agents |
| `.github/prompts/` | Reusable GitHub Copilot prompt files |
| `prompts/` | Tool-agnostic engineering prompts |
| `docs/` | Architecture, protocol, security, testing, ADRs |
| `TODO.md` | Prioritized executable task backlog |
| `ROADMAP.md` | Phase gates and release outcomes |
| `action/` | GitHub Action source scaffold; not yet release-ready |
| `docker/` | Linux server container scaffold |

## Quick start (once Rust is installed)

The current environment used to create this scaffold did not include `rustc` or `cargo`, so the commands below are provided but have **not** been executed here.

```bash
rustup toolchain install stable
cargo fmt --all --check
cargo check --workspace
cargo test --workspace
```

Start the server scaffold (health endpoints only at this stage):

```bash
cargo run -p cratejet-cli -- serve --bind 127.0.0.1:8080
curl -fsS http://127.0.0.1:8080/health/live
```

## First real milestone (P0)

> **Two fresh compatible runners successfully share compiled Rust artifacts.**

1. Runner A starts with an empty local cache, compiles a representative workspace, and uploads artifacts to CrateJet.
2. Runner B uses the same OS/architecture/toolchain/build inputs but a fresh local cache.
3. Runner B retrieves the artifact from CrateJet and reports a remote cache hit.
4. The resulting build/test output is correct.
5. Repeat with compatible macOS runners after Linux passes.

This must be an automated integration test, not a screenshot or a manual claim.

## Configuration reference

The intended sccache hierarchy is:

```bash
export RUSTC_WRAPPER=sccache
export SCCACHE_MULTILEVEL_CHAIN=disk,webdav
export SCCACHE_DIR="$HOME/.cache/cratejet"
export SCCACHE_CACHE_SIZE=5G
export SCCACHE_WEBDAV_ENDPOINT="https://cache.example.com/cache"
export SCCACHE_WEBDAV_TOKEN="$CRATEJET_TOKEN"
export SCCACHE_WEBDAV_KEY_PREFIX="org/repo"
```

The multi-level chain and WebDAV token/endpoint settings are documented by sccache upstream. Validate the exact behavior against the pinned sccache version in compatibility tests. See [sccache WebDAV](https://github.com/mozilla/sccache/blob/main/docs/Webdav.md) and [multi-level caching](https://github.com/mozilla/sccache/blob/main/docs/MultiLevel.md).

For untrusted jobs, do not expose a write token. Use a read-only token (`SCCACHE_WEBDAV_RW_MODE=READ_ONLY`) only when the cache contents are safe to disclose.

## Current limitations

- WebDAV protocol behavior is a compatibility target, not yet implemented end-to-end.
- The initial server endpoints currently expose health checks only.
- Metadata/storage integration is scaffolding, not a complete consistency protocol.
- The action source directory is not yet a publishable GitHub Action.
- S3/R2, multi-node coordination, dashboard, and a native compiler wrapper are out of v1 scope.
- Cross-runner cache hits require compatible compiler inputs; different OS/architectures are not interchangeable.

## Documentation

- [Architecture](docs/architecture.md)
- [WebDAV compatibility contract](docs/protocol-compatibility.md)
- [Storage design](docs/storage-design.md)
- [Security model](docs/security-model.md)
- [Testing strategy](docs/testing-strategy.md)
- [Roadmap](ROADMAP.md)
- [Task backlog](TODO.md)
- [Architecture decisions](docs/adr/)

## Contributing

Read [AGENTS.md](AGENTS.md) and [CONTRIBUTING.md](CONTRIBUTING.md) before changing code. Every implementation task must add or update tests, docs, and `TODO.md` status. Do not mark a task done until its acceptance criteria pass.
