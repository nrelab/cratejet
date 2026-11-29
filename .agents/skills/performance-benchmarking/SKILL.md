---
name: performance-benchmarking
description: Measure cache latency, throughput, hit rate, resource use, and build impact.
---

# CrateJet performance benchmarking


## Benchmark classes
- Cold compile (no cache).
- L1 disk hit.
- L2 remote hit.
- Large PUT/GET sizes.
- Concurrent transfers.
- Duplicate uploads.
- Server under GC pressure.
- Slow/high-latency network.

## Methodology
Hold source revision, lockfile, rustc version, target, flags, runner class, server hardware, network path, and cache state constant. Run multiple trials and report median/p95, variance, bytes, CPU, memory, disk IOPS, and hit/miss counts. Separate compile time from transfer time.

## Avoid
- Unsupported speedup claims.
- Comparing different runner sizes.
- Reusing warm caches in cold-cache trials.
- Claiming a hit from elapsed time alone.

## Output
Reproducible command/script, hardware/software metadata, raw results, analysis, and limitations in `docs/benchmarks/`.
