#!/usr/bin/env bash
# CJ-0405: disk-full (ENOSPC) failure policy.
#
# Mounts a tiny filesystem for the blob store, starts CrateJet with its
# database on the normal filesystem, and verifies:
#   1. A small PUT succeeds.
#   2. A PUT larger than the filesystem fails with 507 Insufficient Storage
#      (never a false success, never a crash).
#   3. The server stays healthy and can still serve the small object.
#
# Linux uses a 32 MiB tmpfs; macOS uses a small APFS disk image.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

WORK="$(mktemp -d /tmp/cratejet-diskfull-XXXXXX)"
MNT="$WORK/mnt"
PORT="${CRATEJET_PORT:-18101}"
BIND="127.0.0.1:${PORT}"
mkdir -p "$MNT"

FS_SIZE_MB=64
PUT_SIZE_MB=96

case "$(uname -s)" in
    Linux)
        sudo mount -t tmpfs -o "size=${FS_SIZE_MB}M" tmpfs "$MNT"
        ;;
    Darwin)
        hdiutil create -size "${FS_SIZE_MB}m" -fs APFS -volname CJFull \
            -ov "$WORK/full.dmg" >/dev/null
        hdiutil attach -nobrowse -mountpoint "$MNT" "$WORK/full.dmg" >/dev/null
        ;;
    *) echo "unsupported OS"; exit 1 ;;
esac

cleanup() {
    pkill -f "cratejet serve --bind ${BIND}" 2>/dev/null || true
    case "$(uname -s)" in
        Linux) sudo umount "$MNT" 2>/dev/null || true ;;
        Darwin) hdiutil detach "$MNT" -force >/dev/null 2>&1 || true ;;
    esac
}
trap cleanup EXIT

cargo build -p cratejet-cli --quiet
CRATEJET_BIN="$ROOT/target/debug/cratejet"

"$CRATEJET_BIN" serve \
    --bind "$BIND" \
    --database "$WORK/meta.db" \
    --storage-root "$MNT/storage" \
    --endpoint-prefix /cache \
    >"$WORK/server.log" 2>&1 &
SERVER_PID=$!
for _ in $(seq 1 50); do
    curl -fsS "http://${BIND}/health/ready" >/dev/null 2>&1 && break
    sleep 0.2
done
curl -fsS "http://${BIND}/health/ready" >/dev/null || {
    echo "server failed to start"; cat "$WORK/server.log"; exit 1;
}

TOKEN_LINE="$("$CRATEJET_BIN" token --database "$WORK/meta.db" create \
    --tenant e2e --name diskfull --scopes read,write)"
TOKEN="$(echo "$TOKEN_LINE" | grep -oE 'cj_[a-f0-9]{64}' | head -1)"
[[ -n "$TOKEN" ]] || { echo "failed to parse token"; exit 1; }

put() { # path size_mb -> http_code
    local path="$1" mb="$2"
    dd if=/dev/zero of="$WORK/body.bin" bs=1m count="$mb" status=none
    curl -s -o /dev/null -w '%{http_code}' \
        -X PUT --data-binary "@$WORK/body.bin" \
        -H "Authorization: Bearer $TOKEN" \
        "http://${BIND}/cache/org/repo/${path}"
}

echo ">> small PUT (expect 201)"
CODE="$(put small 1)"
echo "   -> $CODE"
[[ "$CODE" == "201" ]] || { echo "FAIL: small PUT returned $CODE"; exit 1; }

echo ">> oversized PUT vs ${FS_SIZE_MB}MiB filesystem (expect 507)"
CODE="$(put too-big "$PUT_SIZE_MB")"
echo "   -> $CODE"
[[ "$CODE" == "507" ]] || { echo "FAIL: expected 507, got $CODE"; cat "$WORK/server.log" | tail -10; exit 1; }

echo ">> small GET after ENOSPC (expect 200)"
CODE="$(curl -s -o /dev/null -w '%{http_code}' \
    -H "Authorization: Bearer $TOKEN" \
    "http://${BIND}/cache/org/repo/small")"
echo "   -> $CODE"
[[ "$CODE" == "200" ]] || { echo "FAIL: GET returned $CODE"; exit 1; }

echo ">> readiness still ok"
curl -fsS "http://${BIND}/health/ready" >/dev/null || { echo "FAIL: server unhealthy"; exit 1; }

echo "PASS: disk-full returns 507 and server stays healthy (work dir: $WORK)"
