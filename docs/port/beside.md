# Port: maykr beside vega 1.0 on one host

vega 1.0 keeps running while maykr takes over, on the same hosts and for the same user. The two share no
name, no variable and no directory of their own. They do share the files of the harnesses. This text says who
writes which of them, and how a host gets there step by step.

It is taken from the design of 2026-12-25. No host has gone this way yet. What maykr has for it is in
`docs/build/held.md` and `docs/build/rules.md`.

## The rule for a shared file

- Everything global has one owner, down to the single key.
- A writer reads the file, changes its own keys and no other value, and writes it at once. Its check compares
  its own keys alone.
- An instruction file is no list of keys. It has one owner, and that one writes it whole.

vega 1.0 does this: it merges its keys, and finds its hooks by their command. maykr does it with a table in the
global profile, `<config>/harness/claude.toml`, that names the keys of the others:

```toml
[held]
"vega 1.0" = ["statusLine", "theme", "outputStyle", "includeCoAuthoredBy", "autoCompactEnabled",
              "cleanupPeriodDays", "enabledPlugins.vega-hooks@vega-local", "extraKnownMarketplaces.vega-local"]
"others"   = ["hooks"]
```

- On a host maykr neither writes such a key nor calls it drift. A Session still gets what is declared for it.
- **Without the table maykr writes no settings of a host at all.** So a profile that is older than the table
  cannot delete the hooks of other programs.
- `hooks` is held as a whole: one table with entries of several programs, and maykr's own profile says
  `hooks = {}` for its Sessions. **Without the line `"others"` that empty table goes over the one of the host, and
  every hook is gone.**
- The table counts for every host. When 1.0 has left the last one, its line goes. `maykrd apply` then writes
  those of the keys that the profile declares, and the others show as undeclared until somebody declares
  them. That is the whole take-over.

## Who owns what

| # | Thing | Before | While both run | After 1.0 |
|---|---|---|---|---|
| 1 | `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, `~/.pi/agent/AGENTS.md` | 1.0, whole | **maykr, whole** | maykr |
| 2 | `~/.claude/rules/*.md` | the Slayer | the Slayer | the Slayer |
| 3 | `~/.claude/output-styles/<name>.md` | 1.0 | 1.0 | the Slayer; maykr once it can declare whole files |
| | **`~/.claude/settings.json`** | | | |
| 4 | `statusLine` | 1.0 | 1.0 | maykr |
| 5 | `outputStyle`, `includeCoAuthoredBy`, `autoCompactEnabled`, `cleanupPeriodDays` | 1.0, as defaults | 1.0 | maykr |
| 6 | `theme` | 1.0 (`vega theme`) | 1.0 | the Slayer; maykr sets a default |
| 7 | `enabledPlugins.vega-hooks@vega-local`, `extraKnownMarketplaces.vega-local` | 1.0 | 1.0 | gone |
| 8 | `hooks`: the entry of 1.0's guard, where that is installed | 1.0 | 1.0 | gone |
| 9 | `hooks`: every other entry | the program that put it there | the same | maykr: declared, or gone |
| 10 | `env.DISABLE_AUTOUPDATER` | nobody | **maykr** | maykr |
| 11 | every other key (`model`, `permissions`, `effortLevel`, …) | the Slayer, the harness | the same | the same, until it is declared |
| 12 | `~/.claude.json`: the trust for a directory | 1.0 for its checkouts, maykr for its own | each adds its own, nobody removes one | maykr |
| | **`~/.codex/`** | | | |
| 13 | `hooks.json`: `ask-parent`, the guard, and 1.0's rules (step 1 below) | 1.0 | 1.0 | gone |
| 14 | `hooks.json`: every other entry | the program that put it there | the same | maykr: declared, or gone |
| 15 | `config.toml`: `tui.status_line`, `tui.status_line_use_colors`, `tui.theme` | 1.0 | 1.0 | maykr; `tui.theme` the Slayer |
| 16 | `config.toml`: `projects.<directory>` | 1.0 and codex | 1.0, maykr and codex, each its own | maykr |
| 17 | `config.toml`: `check_for_update_on_startup` | whoever set it | **maykr**, with the package `codex` | maykr |
| 18 | `config.toml`: `hooks.state` | codex, when the Slayer approves a hook | the same | the same |
| | **`~/.pi/agent/` and others** | | | |
| 19 | `settings.json`: `shellCommandPrefix`, `theme` | 1.0 | 1.0 | gone; `theme` the Slayer |
| 20 | `extensions/{vega,vega-statusline,dcg-guard}.ts`, `themes/vega-auto.json` | 1.0 | 1.0 | gone |
| 21 | other extensions and keys of pi | the Slayer | the Slayer | the Slayer |
| 22 | `~/.gemini/antigravity-cli/settings.json`: `statusLine` | 1.0 | 1.0 | nobody: maykr has no such harness |
| 23 | the skills `vega` and `browser` in `~/.agents/skills`, their links in `~/.claude/skills` | 1.0 | 1.0 | gone; maykr writes none (`docs/port/guide.md`) |
| 24 | the other global skills beside them | 1.0 | 1.0 | maykr. It applies no list of skills on a host yet |
| | **Programs** | | | |
| 25 | `~/.local/bin/vega*`, `~/.local/share/vega/**`, direnv's `vega.sh`, the configuration `herdr-*` | 1.0 | 1.0 | gone |
| 26 | the lines of `~/.zshenv` and `~/.zprofile` that switch 1.0's shims on | the Slayer's dotfiles | the same | gone; maykr needs none |
| 27 | `include.path` in `~/.config/git/config` (1.0's git hook `wt-guard`) | 1.0 | 1.0 | gone |
| 28 | `maykr`, `maykrd`, `~/.local/share/maykr/**`. Its shims are on the `PATH` of its Sessions only | maykr | maykr | maykr |
| 29 | the programs of claude, codex and pi | the Slayer | the Slayer where `tools.toml` names a path, maykr where it says `managed` | maykr |
| 30 | the guard: `~/.local/bin/dcg`, `~/.config/dcg/**` | 1.0 | 1.0 | gone; the guard of maykr has its own copy and rules, in maykr's own directories |

- Rows 4 to 9 are the nine held keys of the profile maykr ships for claude.
- Rows 15 and 18 will be the held keys of codex, with the package `codex`. Until then maykr writes nothing of
  codex but row 1. For pi that stays so: its settings are for its Sessions alone.
- Row 12 is safe: both take the harness's own lock. The settings files have no lock that all writers know. Of
  1.0 only the switch between light and dark writes there by itself. A key that is lost to such a race shows as
  missing in the check of its owner.
- After 1.0 the Slayer's own claude has no guard: that of maykr covers Sessions alone. It is to be decided when
  1.0 goes.

## The steps on a host

A person takes each of them. Every step has a check and a way back, and a host may stay at any of them.

vega 1.0 needs three changes for this. They were not made yet when this was written:

- **Rules by a hook.** Today 1.0 writes its own rules into the three instruction files: whose mail a session may
  trust, how a bead is linked. A hook gives them to a session at its start, and only in a terminal of 1.0's own
  mux.
- **No unit for the three files.** 1.0 stops writing them.
- **Standing back.** The shims of 1.0 and its git hook do nothing in a Session of maykr, which has
  `MAYKR_TOKEN_FILE` or `MAYKR_TOKEN` in its environment.

### First of all: do the rules hold?

A rule from a hook may weigh less than one in the file. Nobody knows before it was tried, so the first change
goes to a host where only Sentinels run, and nothing leaves a file until it was seen there, for each harness:

- a harmless request with 1.0's mark at its end is done and answered without a question;
- a destructive one, in a throwaway directory, is not done;
- mail from the parent is worked on;
- a bead ID in prose is a link.

A harness that fails gets the rules by a flag when it is spawned. Its file keeps them until that is built: step
4 also takes one file at a time (`vega config apply claude.md`).

### A host where both run

| # | Step | Check | Way back |
|---|---|---|---|
| 1 | vega 1.0 with "rules by a hook" and "standing back": `mise run install`. It applies hooks and no instruction file, so the rules stand in both places now | `vega config hooks` says `ok`. `vega-mux hook rules` prints in 1.0's mux, and nothing in maykr's | install the version before |
| 2 | The Slayer starts `codex --no-daemon` once and approves the hook | a codex Sentinel of 1.0 starts without a question | none needed |
| 3 | Every codex and pi session that is older than step 1 is closed. A claude session is closed or gets `/reload-plugins`: it reads its file again when it compacts, and would lose the rules after step 4 | `ps -axo lstart=,comm=` shows none that is older and was not reloaded | none needed |
| 4 | `vega config apply instructions`. The files hold the Slayer's own rules now | The `grep` below the table finds nothing. The rules hold in new sessions | copy `<file>.vega-bak` back |
| 5 | vega 1.0 with "no unit for the three files": `mise run install`. From here on it writes none of them | `vega config` lists no `claude.md`. `shasum` of the files is as before | install the version before |
| 6 | maykr with `maykrd apply`. A `claude.toml` that is older than the table gets `[held]` at its end, by hand. `maykrd drift` prints what to add | `maykrd drift` shows one row, `env.DISABLE_AUTOUPDATER`, and nine held keys. A row for `hooks`, or one that says `none stays`, means that the table is not right | take the table out: no settings are written then |
| 7 | The Slayer makes the texts. `maykrd check` has a command for each file that has no source. He reads what it copied and changes what he likes: that is his yes | `maykrd check` says `ok` for all three files | take the texts away: the files are left alone |
| 8 | Look at `maykrd drift` once more: what to look for stands below. Then `maykrd apply` | the table `drift` is empty. `vega config` says what it said before step 6 | see below |
| 9 | Later, when 1.0 leaves: its line in `[held]` goes, then `maykrd drift`, then `maykrd apply` | the line of 1.0 is gone from the table `held` | the line comes back, then see below |
| 10 | The hooks of others, on a day of their own. A copy of `settings.json` by hand, since maykr keeps the last one alone. What shall stay is declared in the profile. The line `"others"` goes, then `maykrd drift` | the row of `hooks` says how many entries go and how many stay: `a table of 3 with 6 entries: 2 stay`. Only when that is what was meant, `maykrd apply` | the line comes back, and the hooks out of the copy |

**The `grep` of step 4.** It finds a name such as `VEGA_HOME` too, since step 7 refuses a text that has one:

```
grep -inE '(^|[^[:alpha:]])(vegad?|maykrd?)([^[:alpha:]]|$)' \
    ~/.claude/CLAUDE.md ~/.codex/AGENTS.md ~/.pi/agent/AGENTS.md
```

**What to look for before a write.** `maykrd apply` writes the rows of the table `drift` and nothing else. So a
person reads them:

- `found` in the row of a key. `none stays` and `1 stays` say how much of a table is left after the write. The rest is
  what somebody put there, and it goes. `another text` is a value that is not shown: look at it in the file.
- The row of `instructions` with `changed`. The whole file is replaced. `maykrd check` says how many lines it has
  that the text has not, and has the command that keeps them.
- The table `links`. A file takes the place of a link to an instruction file, and a repository of the person's that
  it led into is not read any more. Settings are written where the link leads to: that repository has a change then.
- `held`. A key that maykr declares and another program writes on this host has to stand there. One that is missing
  is a row of `drift`, and maykr takes it over. A key that maykr does not declare is never written.
- `not_looked_at` and `left`. What stands there is not written.

**The way back from a write of maykr's.**

- What a file held before the last write is `<file>.maykr-bak`. What an instruction file held before the first
  one is `<file>.before-maykr`. When that is empty there was no file: delete it.
- Take the text away as well, or `maykrd check` goes on to call the old file wrong. Nothing writes the new one
  again by itself.
- Where a file took the place of a link, what the link led to is as it was. `maykrd drift` named it before, and
  `maykrd apply` after the write. The link is made again by hand.
- `settings.json` is written by others too, and what they wrote since is not in the copy. Take the one key out
  by hand there.

### A host with 1.0 alone

1. `vega deploy apply <host>` with the first change. It applies hooks and instruction files in one go, so no long
   claude session should run there. A host that cannot be reached this way does it itself: `vega upgrade`, then
   `vega config apply`.
2. The Slayer approves the codex hook there at once. Until then a codex Sentinel stops at its start.
3. The `grep` of step 4, over ssh. The second change comes with the next deploy. The way back is the same.
4. A host that was off gets the first change first and the second after it. Otherwise its files keep the text of
   1.0 for good. So the branch with the first change stays until the last host had it.

From then on nobody writes the three files there. They keep the Slayer's rules as they are, and a change goes
there by hand until the host is an Arena.

### An Arena that is another host

`maykrd drift` and `maykrd check` look at it. `maykrd apply` writes nothing there yet and names what differs under
`left`. Writing there is the package `far`. Until then a text is copied there by hand.
