# Claude Code entrypoint

Read [`AGENTS.md`](AGENTS.md) first. It is the canonical project instruction file.

Before implementation:
1. Read `TODO.md` and `ROADMAP.md`.
2. Read the relevant `.agents/skills/*/SKILL.md`.
3. Use the appropriate specialist definition in `.claude/agents/`.
4. Implement one bounded task with tests and docs.
5. Do not claim checks passed unless you ran them and captured the result.

Keep all AGENTS.md invariants, especially cache correctness, tenant isolation, atomic storage, streaming, and the Linux Docker/macOS native-action distinction.
