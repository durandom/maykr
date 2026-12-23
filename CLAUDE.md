# vega 2.0

A software factory for one human. Read `MANIFEST.md` (what and why) and `PLAN.md` (what next)
before any work. `docs/scenarios.md` is the stress test behind both.

## How to work here

- Follow `PLAN.md` step by step. Tick a step only when its exit test passes and the check is
  green. Record a decision you had to make in `PLAN.md` under the step.
- Test first, always: write the failing test, then the code.
- Every building block is a trait (the facade) with contract tests, an in-memory fake and one
  real adapter. Fake and adapter pass the same contract tests.
- The core depends on facades only. A backend name (`bd`, `dolt`, `rex`, `gh`, `claude`)
  outside its adapter crate fails the check.
- Use the manifest's vocabulary in code and docs. Do not invent synonyms.
- Every CLI follows AXI (https://axi.md/).
- Invariants in the manifest are code, never prompts.
- If the manifest is wrong or silent, stop and ask the Slayer; do not design around it.

## Boundaries

- Do not use vega 1.0 tooling (`vega`, `bd` shims, hooks) to build this.
- Code may be copied from `../vega` when it fits a contract here; bring its tests.
- Nothing is installed on a host and no real service is touched before `PLAN.md` step 11.
  Adapter tests use throwaway directories and databases.
- Never commit key material, not even fake test keys.

## Build

One check, the same locally and in CI:

```
sh scripts/check.sh
```

It runs `cargo fmt --check`, clippy with warnings as errors, the tests and the backend-name
check (`scripts/check-backend-names.sh`, with its own test). `mise run check` runs the same
script. The script sets `CARGO_TARGET_DIR` to `target/` in this repository itself; a bare
`cargo` call outside it must set it too.
