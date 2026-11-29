# Contributing to CrateJet

## Before opening a change

1. Read `AGENTS.md`.
2. Find an existing task in `TODO.md`; create one if needed.
3. Read the relevant skill in `.agents/skills/` and any related ADR.
4. Keep the change small enough to review independently.

## Required checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

For action changes, add Node tests and run the action build. For protocol changes, run the pinned sccache compatibility suite. For storage/auth changes, include adversarial tests.

## Pull request checklist

- [ ] Task ID linked.
- [ ] Acceptance criteria stated.
- [ ] Tests added or updated.
- [ ] Security impact considered.
- [ ] Docs and configuration examples updated.
- [ ] No secrets or user artifacts committed.
- [ ] Checks actually run and results recorded.
- [ ] `TODO.md` status updated with evidence.

## Design changes

Changes to cache-key semantics, storage consistency, tenant isolation, protocol behavior, or deployment topology require an ADR before implementation.
