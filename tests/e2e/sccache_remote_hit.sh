#!/usr/bin/env bash
# CJ-0401/CJ-0403: sccache cold-build / warm-build remote-hit proof.
#
# Simulates "Runner A writes, fresh Runner B reads" on a single machine by
# wiping SCCACHE_DIR between runs (an empty L0 disk cache forces remote L1
# reads). Requires: cargo, curl, python3, and the pinned sccache binary.
#
# Usage:
#   SCCACHE_BIN=/path/to/sccache tests/e2e/sccache_remote_hit.sh
#
# Environment overrides:
#   SCCACHE_BIN       path to sccache v0.19.0 (downloaded automatically if unset
#                     and SCCACHE_VERSION is set; see docs/sccache-version.md)
#   SCCACHE_VERSION   release tag to download (default: v0.19.0)
#   CRATEJET_BIN      path to cratejet binary (default: cargo build output)
#   WORKSPACE_PKGGS   space-separated -p packages to build (default: the three
#                     leaf library crates, which are cacheable and fast)
#
# Exit non-zero if remote writes or remote hits are not observed.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

SCCACHE_VERSION="${SCCACHE_VERSION:-v0.19.0}"
WORKSPACE_PKGGS="${WORKSPACE_PKGS:--p cratejet-core -p cratejet-protocol -p cratejet-storage}"

WORK="$(mktemp -d /tmp/cratejet-e2e-XXXXXX)"
PORT="${CRATEJET_PORT:-18099}"
BIND="127.0.0.1:${PORT}"
ENDPOINT="http://${BIND}/cache"

cleanup() {
    [[ -n "${SERVER_PID:-}" ]] && kill "$SERVER_PID" 2>/dev/null || true
    "$SCCACHE_BIN" --stop-server >/dev/null 2>&1 || true
    pkill -f "cratejet serve --bind ${BIND}" 2>/dev/null || true
}
trap cleanup EXIT

# --- locate or fetch the pinned sccache binary -------------------------------
if [[ -z "${SCCACHE_BIN:-}" ]]; then
    SCCACHE_BIN="$WORK/sccache"
    if [[ ! -x "$SCCACHE_BIN" ]]; then
        os="$(uname -s)"
        arch="$(uname -m)"
        case "$arch" in
            arm64|aarch64) arch="aarch64" ;;
            x86_64|amd64) arch="x86_64" ;;
        esac
        case "$os" in
            Darwin) target="${arch}-apple-darwin" ;;
            Linux) target="${arch}-unknown-linux-musl" ;;
            *) echo "unsupported OS: $os"; exit 1 ;;
        esac
        url="https://github.com/mozilla/sccache/releases/download/${SCCACHE_VERSION}/sccache-${SCCACHE_VERSION}-${target}.tar.gz"
        echo ">> downloading $url"
        curl -fsSL "$url" -o "$WORK/sccache.tar.gz"
        tar -xzf "$WORK/sccache.tar.gz" -C "$WORK"
        found="$(find "$WORK" -name sccache -type f | head -1)"
        [[ -n "$found" ]] || { echo "sccache binary not found in archive"; exit 1; }
        mv "$found" "$SCCACHE_BIN"
        chmod +x "$SCCACHE_BIN"
    fi
fi
SCCACHE_BIN="$(cd "$(dirname "$SCCACHE_BIN")" && pwd)/$(basename "$SCCACHE_BIN")"
echo ">> sccache: $($SCCACHE_BIN --version)"

# --- build cratejet ----------------------------------------------------------
if [[ -z "${CRATEJET_BIN:-}" ]]; then
    cargo build -p cratejet-cli --quiet
    CRATEJET_BIN="$ROOT/target/debug/cratejet"
fi
echo ">> cratejet: $CRATEJET_BIN"

# --- start server ------------------------------------------------------------
"$CRATEJET_BIN" serve \
    --bind "$BIND" \
    --database "$WORK/meta.db" \
    --storage-root "$WORK/storage" \
    --endpoint-prefix /cache \
    >"$WORK/server.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 50); do
    curl -fsS "http://${BIND}/health/ready" >/dev/null 2>&1 && break
    sleep 0.2
done
curl -fsS "http://${BIND}/health/ready" >/dev/null || { echo "server failed to start"; cat "$WORK/server.log"; exit 1; }

# --- issue a token -----------------------------------------------------------
TOKEN_LINE="$("$CRATEJET_BIN" token --database "$WORK/meta.db" create --tenant e2e --name runner-a --scopes read,write)"
TOKEN="$(echo "$TOKEN_LINE" | grep -oE 'cj_[a-f0-9]{64}' | head -1)"
[[ -n "$TOKEN" ]] || { echo "failed to parse token from: $TOKEN_LINE"; exit 1; }
echo ">> token issued (redacted)"

export CARGO_INCREMENTAL=0
export RUSTC_WRAPPER="$SCCACHE_BIN"
export SCCACHE_MULTILEVEL_CHAIN=disk,webdav
export SCCACHE_WEBDAV_ENDPOINT="$ENDPOINT"
export SCCACHE_WEBDAV_TOKEN="$TOKEN"
export SCCACHE_CACHE_SIZE=100M

stats() { "$SCCACHE_BIN" --show-stats | grep -E "$1" | awk '{print $NF}'; }

# --- Runner A: cold build ----------------------------------------------------
export SCCACHE_DIR="$WORK/l0-a"
export CARGO_TARGET_DIR="$WORK/target-a"
echo ">> cold test run (Runner A)"
cargo test $WORKSPACE_PKGGS --quiet 2>&1 | tee "$WORK/test-a.log" | tail -3
[[ "$(grep -c 'test result: ok' "$WORK/test-a.log")" -ge 3 ]] \
    || { echo "FAIL: Runner A tests did not pass"; exit 1; }

# Give opendal's async L1 writer a moment, then read stats.
sleep 2
"$SCCACHE_BIN" --show-stats > "$WORK/stats-a.txt"
L1_WRITES_A="$(stats 'L1 .webdav. writes')"
L1_FAILURES_A="$(stats 'L1 .webdav. write failures')"
echo ">> Runner A: L1 writes=$L1_WRITES_A failures=$L1_FAILURES_A"
[[ "${L1_WRITES_A:-0}" -gt 0 ]] || { echo "FAIL: no remote writes observed"; cat "$WORK/stats-a.txt"; exit 1; }
[[ "${L1_FAILURES_A:-0}" -eq 0 ]] || { echo "FAIL: remote write failures observed"; exit 1; }

# --- Runner B: fresh local cache, same target dir ----------------------------
"$SCCACHE_BIN" --stop-server >/dev/null 2>&1 || true
export SCCACHE_DIR="$WORK/l0-b"
# Force recompilation of the leaf crates so keys match Runner A's uploads.
touch crates/cratejet-core/src/lib.rs crates/cratejet-protocol/src/lib.rs crates/cratejet-storage/src/lib.rs
# Reuse target-a so --out-dir (part of the cache key) is identical.
export CARGO_TARGET_DIR="$WORK/target-a"
echo ">> warm test run (fresh Runner B local cache)"
cargo test $WORKSPACE_PKGGS --quiet 2>&1 | tee "$WORK/test-b.log" | tail -3
[[ "$(grep -c 'test result: ok' "$WORK/test-b.log")" -ge 3 ]] \
    || { echo "FAIL: Runner B tests did not pass"; exit 1; }
sleep 1
"$SCCACHE_BIN" --show-stats > "$WORK/stats-b.txt"
L1_HITS_B="$(stats 'L1 .webdav. hits')"
echo ">> Runner B: L1 hits=$L1_HITS_B"
[[ "${L1_HITS_B:-0}" -gt 0 ]] || { echo "FAIL: no remote hits observed"; cat "$WORK/stats-b.txt"; exit 1; }

# --- verify build outputs ----------------------------------------------------
# Cache-hit compiles must still materialize real artifacts for each crate.
for pkg in cratejet-core cratejet-protocol cratejet-storage; do
    name="${pkg//-/_}"
    found=0
    for pattern in \
        "$WORK/target-a/debug/deps/lib${name}-"*.rlib \
        "$WORK/target-a/debug/deps/lib${name}-"*.rmeta \
        "$WORK/target-a/debug/lib${name}.rlib"; do
        [[ -e "$pattern" ]] && found=1 && break
    done
    if [[ "$found" -eq 0 ]]; then
        echo "FAIL: missing artifact for $pkg"
        find "$WORK/target-a" -name "*${name}*" | head -5
        exit 1
    fi
done

# --- CJ-0405: server outage must not break the build -------------------------
echo ">> outage test (server down, fresh local cache)"
kill "$SERVER_PID" 2>/dev/null || true
wait "$SERVER_PID" 2>/dev/null || true
"$SCCACHE_BIN" --stop-server >/dev/null 2>&1 || true
export SCCACHE_DIR="$WORK/l0-outage"
touch crates/cratejet-core/src/lib.rs crates/cratejet-protocol/src/lib.rs crates/cratejet-storage/src/lib.rs
if ! cargo test $WORKSPACE_PKGGS --quiet >/dev/null 2>&1; then
    echo "FAIL: build failed while remote cache was unavailable"
    exit 1
fi
echo ">> outage test passed (compilation succeeded with remote down)"

# --- CJ-0405: remote auth failure must not break the build -------------------
echo ">> write-failure policy test (invalid token, fresh local cache)"
"$CRATEJET_BIN" serve \
    --bind "$BIND" \
    --database "$WORK/meta.db" \
    --storage-root "$WORK/storage" \
    --endpoint-prefix /cache \
    >"$WORK/server2.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 50); do
    curl -fsS "http://${BIND}/health/ready" >/dev/null 2>&1 && break
    sleep 0.2
done
"$SCCACHE_BIN" --stop-server >/dev/null 2>&1 || true
export SCCACHE_DIR="$WORK/l0-denied"
export SCCACHE_WEBDAV_TOKEN="cj_$(printf '0%.0s' {1..64})"
touch crates/cratejet-core/src/lib.rs crates/cratejet-protocol/src/lib.rs crates/cratejet-storage/src/lib.rs
if ! cargo test $WORKSPACE_PKGGS --quiet >/dev/null 2>&1; then
    echo "FAIL: build failed while remote rejected requests"
    exit 1
fi
"$SCCACHE_BIN" --show-stats > "$WORK/stats-denied.txt"
echo ">> write-failure policy passed (compilation succeeded with remote auth failures)"

echo "PASS: remote write + remote hit + output + failure-policy verified (work dir: $WORK)"
