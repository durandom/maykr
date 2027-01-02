# maykr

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
- The HUD is a view of the CLI: whatever it shows, a `maykr` command says too, from the same
  code. A change that gives the HUD something new brings the command in the same change.
- Invariants in the manifest are code, never prompts.
- If the manifest is wrong or silent, stop and ask the Slayer; do not design around it.

## Boundaries

- Do not use vega 1.0 tooling (`vega`, `bd` shims, hooks) to build this.
- Look at vega 1.0 first (`../vega`: code, `docs/design/`, its tests). It solved many of
  these problems and paid for the lessons. Before building a block, find what it has, reuse
  the code or the design where it fits a contract here (code arrives with its tests), and
  write under the step in `PLAN.md` what was reused or why not. `docs/reuse-from-vega1.md`
  is the map.
- Nothing is installed on a host and no real service is touched before `PLAN.md` step 11.
  Adapter tests use throwaway directories and databases.
- Never commit key material, not even fake test keys.

## Build

One check, the same locally and in CI, in two tiers:

```
sh scripts/check.sh          # the everyday check, about a minute
sh scripts/check.sh --full   # every test there is
```

It runs `cargo fmt --check`, clippy with warnings as errors, the tests, the backend-name
check (`scripts/check-backend-names.sh`) and the check that the HUD works nothing out by itself
(`scripts/check-hud-view.sh`), each with its own test. `mise run check` and
`mise run check-full` run the same script. The script sets `CARGO_TARGET_DIR` to `target/` in
this repository itself; a bare `cargo` call outside it must set it too.

## How to test

- While you work: `sh scripts/check.sh`, or `cargo test -p <crate>`. Both leave out what
  carries `#[ignore = "full check: ..."]`.
- When you change an adapter: its marked tests too, with
  `cargo test -p <crate> -- --include-ignored`. In front of it,
  `sh scripts/in-memory-tmp.sh` keeps their files in memory: many times faster.
- In a Session on an Arena without the real tools (work store, guard, worktrees):
  `MAYKR_TEST_BD=skip MAYKR_TEST_DCG=skip MAYKR_TEST_WT=skip sh scripts/check.sh --full`. It
  names at its end what was not run. Switch off only a tool that is not there: one that is
  missing and not switched off is red.
- What a rule, an order, a deadline or a text comes to is tested on the fakes, with a clock that
  is set. A real tool is for the place where maykr touches it, and for what deletes files or
  writes on the main line.
- Mark a new test when it runs a real tool (git too), waits for seconds of real time, or
  starts hundreds of processes: `#[ignore = "full check: needs the real git"]`. No other test
  is marked. A contract takes the mark as its first words:
  `forge_contract!(#[ignore = "full check: ..."] || ...)`.
- A test that writes a program and starts it uses `maykr_testkit::put_program`, never
  `fs::write`: on Linux the start fails now and then otherwise ("Text file busy").
- A test that finds its tool switched off returns through `maykr_testkit::not_run(&why)`. The
  check shows these lines at its end; read them.

What runs when:

- Before a landing: the everyday check, on fakes alone. The gate of this Project runs it.
- Beside it, in the CI, on every push: the full check. While it is red on `main`, nothing new
  lands until it is mended.
- Once before every install: the rehearsals, and the real tests of the tools the CI does not
  have (the mux, the worktrees). `sh scripts/gate.sh` is that, with `MAYKR_TEST_BD` and
  `MAYKR_TEST_WT` naming the two tools by absolute paths. It runs the full check and the
  rehearsal at once and ends with 0 when both did. Until then leave the tree alone.

The switches (`MAYKR_TEST_*`) are in `docs/build/fast.md`, the numbers of today in
`docs/build/fewer.md`.
