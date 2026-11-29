#!/usr/bin/env python3
"""Package raw capture_webdav.py output into committed fixtures (CJ-0002).

Reads exchange directories produced by scripts/capture_webdav.py and writes
sanitized fixtures to tests/fixtures/webdav/. Bodies are only kept when they
are small enough to be meaningful in a fixture (<= MAX_BODY_BYTES); larger
bodies are represented by their sha256/size in meta.json.

Exchanges with 5xx responses are skipped: they record a since-fixed server
bug (SQLITE_BUSY under concurrent PUTs) rather than client behavior.
"""

import argparse
import json
import os
import shutil
import sys

MAX_BODY_BYTES = 8192


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("capture_dir")
    parser.add_argument("out_dir")
    args = parser.parse_args()

    kept = skipped = 0
    methods: dict[str, int] = {}
    exchange_dirs = []
    for dirpath, _dirnames, filenames in os.walk(args.capture_dir):
        if "meta.json" in filenames:
            exchange_dirs.append(dirpath)
    for exdir in sorted(exchange_dirs):
        meta_path = os.path.join(exdir, "meta.json")
        with open(meta_path) as f:
            meta = json.load(f)
        if meta.get("response_status", 0) >= 500:
            skipped += 1
            continue
        rel = os.path.relpath(exdir, args.capture_dir)
        exchange_name = "_".join(rel.split(os.sep))
        dest = os.path.join(args.out_dir, exchange_name)
        os.makedirs(dest, exist_ok=True)
        for fname in ("request.txt", "response.txt", "meta.json"):
            src = os.path.join(exdir, fname)
            if os.path.isfile(src):
                shutil.copy2(src, os.path.join(dest, fname))
        for fname in ("request.bin", "response.bin"):
            src = os.path.join(exdir, fname)
            if os.path.isfile(src) and os.path.getsize(src) <= MAX_BODY_BYTES:
                shutil.copy2(src, os.path.join(dest, fname))
        methods[meta["method"]] = methods.get(meta["method"], 0) + 1
        kept += 1

    with open(os.path.join(args.out_dir, "INDEX.json"), "w") as f:
        json.dump({"exchanges": kept, "skipped_5xx": skipped, "methods": methods}, f, indent=2)
    print(f"kept={kept} skipped_5xx={skipped} methods={methods}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
