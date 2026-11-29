---
name: Benchmark CrateJet
description: Reusable CrateJet engineering prompt.
---


Design or execute a reproducible benchmark for **[SCENARIO]**. Hold compiler version, source, lockfile, build flags, target, runner hardware, server hardware, network, and cache state constant. Measure wall time, CPU, memory, bytes, throughput, p50/p95 latency, and cache stats. Include cold build, L1 and L2 results where relevant. Do not claim speedups from a single run. Save methodology and raw results under `docs/benchmarks/`.