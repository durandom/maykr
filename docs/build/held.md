# Build: the keys of a host that others hold (`held`)

maykr and vega 1.0 run side by side on the same hosts, and more programs put their hooks into the same
settings file. The profile maykr ships for claude says `hooks = {}`, so writing it to a host would have
deleted the hooks of all of them. Now a profile names the keys that somebody else holds, and maykr leaves
those alone. Branch `b-held`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited; the wording for
them is at the end.

## The table

In the global layer, `<config>/harness/<harness>.toml`:

```toml
[managed]
"env.DISABLE_AUTOUPDATER" = "1"
hooks = {}

[held]
"vega 1.0" = ["statusLine", "theme", "enabledPlugins.vega-hooks@vega-local"]
"others"   = ["hooks"]
```

- A line is `"<owner>" = ["<key>", ...]`. The owner is any text that can be shown.
- On a host a held key is neither written nor called drift. A Session still gets what is declared for it:
  here every Session has no hooks, and the hooks of the host stay.
- **Without the table no settings of a host are written.** An empty table says that nobody else writes.
- A key has one owner. Refused are a key named twice, a held key above or below another held one, and a held
  key above or below a declared one. The same key may be both declared and held.
- Only the global layer may have the table.

What happens to a key of a host's settings:

| The key is | The host has | `drift` says | `apply` | `apply` without the table |
|---|---|---|---|---|
| managed | another value, or none | `changed`, `missing` | writes it (`set`) | leaves it (`left`) |
| fleeting | none | `missing` | writes the default (`defaulted`) | leaves it (`left`) |
| fleeting | a value | nothing | leaves it | leaves it |
| secret | anything | nothing | leaves it | leaves it |
| held, declared or not | anything | nothing | leaves it | |
| none of these | a value | `undeclared` | leaves it | leaves it |

The instruction file of a host is no key. It has one owner, so its text is written without the table too.

## What was built

- **`maykr-core`** (`harness_config`):
  - `[held]` in a profile: `held`, `holder`, `hold`, and `host_settings`, which are the settings that count
    for a host.
  - `host_text`, the text of a host's instruction file. It is apart from `instructions`, which are for
    Sessions. No profile file has it: whoever reads the configuration sets it with `set_host_text`.
  - What the layers give a Session has neither. An adapter that got it for a host by mistake would write no
    settings there.
  - `Applied::left`: the declared keys that differ and were not written, because the table is missing.
- **Contract** (`maykr-testkit/src/harness_config_contract.rs`): eight cases more, 23 in all with the one of
  the tiers. `drift` now names every write, a default too. A bench says with `owns_settings` whether the
  settings of a host are the daemon's at all. The fake keeps all of it.
- **`harness-files`**:
  - `instructions::apply` compares the file with the declared text and writes it, for all three harnesses. The
    first write leaves what was there as `<file>.before-maykr`, and nothing overwrites that. Where there was no
    file, the copy is empty. Where it cannot be made, nothing is written.
  - `host::rewrite` changes a file that others write into as well. It compares the file with what it had read
    right before it replaces it, and works the change out again when somebody was faster.
- **`harness-claude`**: keeps the contract. Its shipped profile names nine held keys: eight of vega 1.0, and
  `hooks`. On a home made like a real one it writes one key, `env.DISABLE_AUTOUPDATER`.
- **`harness-codex` and `harness-pi`**: still shells, but the instruction file of a host is theirs already
  (`~/.codex/AGENTS.md`, `~/.pi/agent/AGENTS.md`), with or without a profile.

## For the packages that come next

**`rules`**

- Call `set_host_text` on the global layer, then `drift` and `apply` with that layer. Never use what
  `Layers::effective` gives: it has neither the text nor the table.
- An empty text is a declared one and empties the file. An empty source is yours to refuse.
- `Profile::held` is the table `held` of `maykrd drift`. When it is `None`, only the text is written and
  `Applied::left` names the keys. A `claude.toml` that `maykrd init` wrote before has no table, and `init`
  changes no file that is there: this is the case to explain.
- A default that is not set comes as `missing`. `Profile::get` tells which kind the key is.
- The row of the text has the key `instructions` and says how many lines each text has. For "2 lines more"
  you need both texts: `instructions_file(host)` of each adapter, read with `host::From::text`.
- A harness that is not set up answers `Unreadable` with "the harness has not been set up for this user".
- A link that leads nowhere in place of one of these files answers `Unreadable` with "it is a link that leads
  nowhere", to `drift` too. Nothing of that harness is shown or written until a person takes the link away.
- `apply` writes up to three files, one after the other. When it answers with an error, those before may be
  written. Look again with `drift` and show that; the next `apply` does the rest.
- An empty `<file>.before-maykr` says that there was no file. Whoever goes back deletes the file then.
- Two harnesses may read one file, the second by a link. That is fine: the link becomes a file with the text of
  its own harness, and the first copy beside it holds what the person had.
- `[held]` in a narrower layer is refused already, and the daemon then refuses the configuration. It names
  the directory of the Project's profiles and not the file. `ProfileError::NotGlobal` tells the case.
- For another Arena there is `instructions::drift(From::There(&files), ...)`. Nothing writes there yet.
- codex's shell refuses a profile that declares a setting for a host, and its text is not written then. It
  writes the text without a profile. Nothing makes a `codex.toml` yet: `init` writes claude's alone.
- The last sentence of `adapters/maykrd/src/drift.rs` still speaks of the install.

**`codex`**

- Replace the `HarnessConfig` of the shell. `DIR`, `instructions_file` and the call of
  `instructions::apply` can stay.
- Change the settings in `config.toml` with `host::rewrite`, under the lock of vega 1.0
  (`docs/build/files.md`). codex and the person write there too, and no lock of codex is known. `rewrite` sees
  what they write, leaves a file alone when the new text is the old one, and keeps a link. `host::replace` is
  for a file that is ours whole.
- Read everything and take that lock before `instructions::apply`. Else a write is refused when another one is
  done already.
- Compare and write what `Profile::host_settings` gives. `Profile::held` is also needed to name what nobody
  declared: a table is looked into where a held key lies in it.
- The shipped profile needs the table: `"vega 1.0" = ["tui.status_line", "tui.status_line_use_colors",
  "tui.theme"]` and `"codex" = ["hooks.state"]`.
- `projects` would show as undeclared on every host, since the trust for a directory lies there and no
  profile declares it. For claude it lies in a file of which only the declared keys are looked at.
- codex does not read `~/.codex/AGENTS.md` when an `AGENTS.override.md` lies beside it that is not blank (its
  source, `codex-home/src/instructions/mod.rs`). No look names that file.

**`pi`**: its bench gives `false` for `owns_settings` and for `asks_for_trust`. The cases about the settings
of a host then do nothing, and another one checks that none is written or named.

**`far`**

- The copy that stays for good needs a script of its own on another host.
- The script that replaces a file there (`PUT` in `harness-files/src/checkout.rs`) does not know the two rules
  about links yet: it replaces every link by a file. The trust for a directory goes through it today.

**Merged with `tiers` and `config`** (`docs/port/tiers.md`, `docs/port/config.md`): a profile may have `[tiers]`
and `[held]`. What the layers give a Session keeps the first and drops the second. The shipped profile
declares `statusLine` for the Sessions, and vega 1.0 holds that key on a host: there its own line stays.

## Decided

- Decided: `drift` names what differs without the table too. An empty answer would read as "the host is as
  declared".
- Decided: who holds a key holds what lies above and below it. A narrower layer may still declare such a
  key: its settings are for Sessions.
- Decided: a table is looked into where somebody holds a key in it. In `enabledPlugins` the plugin of
  vega 1.0 is left out, and the others are named one by one.
- Decided: a value that stands where only a login would lie is named, without the value. It was passed over
  before, as if somebody had declared it.
- Decided: the declared keys that claude keeps in `~/.claude.json` count as settings of the host. Without the
  table they are not written. The trust for a directory is no setting and is written as before.
- Decided: `apply` reads everything and takes the lock of `~/.claude.json` before it writes anything. The text
  goes first, since it can still be refused. Then the settings are read again and written at once: no lock is
  common to all who write there.
- Decided: where a host had no instruction file, the first write leaves an empty `<file>.before-maykr`. So the
  second write finds a copy and does not keep a text of maykr's under that name.
- Decided: a link in place of `settings.json` or `~/.claude.json` stays, and the file it leads to is written, as
  in vega 1.0. The usual copy lies beside the link. A link in place of an instruction file is replaced by a
  file, and what it leads to stays: that file may be read by another harness, which gets a text of its own.
- Decided: a link that leads nowhere is an error, here and on another host. Nobody can say what it held.
- Decided: whoever deletes `<file>.before-maykr` gets a new one with the next write, and that one can hold a
  text of maykr's. It is the only way to such a copy. Nothing else remembers that there was a first one, and a
  person who cleans up takes the other copy away as well.
- Decided: the new tests of the core stand beside the code. The older ones are in
  `maykr-core/tests/types/`, which belongs to the package `core`.

## Decided, and judged sound in the review

1. Only a file that is owned whole gets the copy that stays for good. `settings.json` and `~/.claude.json`
   have the usual copy, which every write replaces. Only our keys change there, and both files may hold a
   login, which would then lie in one more file for good.
2. codex's shell refuses a profile that declares a setting for a host, and writes nothing then. It could
   write the text and pass over the settings, but `drift` would then say "as declared" of something nobody
   looked at.
3. The contract got `owns_settings`, which no design asked for. Without it `pi` could not run the contract,
   and that package may not change it.

## Mended in the review

Each has a test that was red.

- **A copy named "before maykr" held maykr's text**, in two cases. Where a host had no instruction file, the
  second write kept our own first text. And where the file was a link to one that maykr had taken over for
  another harness, the first write kept that text.
- **A link that leads nowhere was taken for a missing file** and replaced, without a copy or a word.
- **A link in place of `settings.json` or `~/.claude.json` was replaced by a file.** Whoever wrote through that
  link before wrote past the harness from then on. vega 1.0 replaces a link only when it owns the file whole.
- **A write that failed left the first copy.** What the person wrote after that was then never kept for good.
- **`~/.claude.json` was locked after the text and the settings were written.** When the lock could not be had,
  the answer was an error, and two files were written.
- **Two writers of maykr at the same moment.** At an instruction file the second one wrote again what was
  there already, and the usual copy lost what a hand had written. They take turns now, and the second looks
  again. In one process both used one name for the new file and took it from each other. Each new file has a
  name of its own now.
- **What another program wrote into the settings just before they were replaced was lost.** The copy and the
  writing to the disk lie in between. The file is compared again as the last thing now.
- **A key of `~/.claude.json` that stands in `settings.json` was passed over** when the profile declares it. The
  program does not read it there, so it is named as undeclared.
- On a Mac a file can be locked against every change (`chflags uchg`). The copy got the same lock, and nobody
  could take it away again. A copy has the content and the mode now, and nothing else.

## Open

- Two programs that write a settings file at the same moment can still lose a value of one of them. What
  remains is the moment between the last comparison and the replacing.
- On another host a link is still replaced by a file (`harness-files/src/checkout.rs`, the last line of `PUT`).
  Only the trust for a directory is written there today.
- The first copy needs a file system with hard links, so that nothing is overwritten. Where there are none, an
  instruction file is not written, and the error names the copy.
- A key with a dot or a blank in one of its names cannot be written in a profile, so it cannot be held by
  itself. That was so before. The table around it can be held.

## Tested

- Red first, on what they assert: the tests of the core (9), seven cases of the contract on the unchanged
  fake, claude's tests on the unchanged adapter, the first copy, and both shells.
- Three cases of the contract passed on the fake at once, and one test of claude (what another program writes
  in between is kept) was written after the code. Each turned red when its rule was taken out.
- Each new rule was taken out once, 102 changes in all: core 19, contract and fake 19, `harness-files` 17,
  `harness-claude` 33, both shells 14. All but one turned a test red. The one that did not showed code that
  hid a stray value (see "Decided"); it is gone.
- A settings file made like a real one, with ten hooks of several programs, keys of vega 1.0, the person's
  own and one of ours: after a write only our key differs, byte for byte. Its values are made up.
- What the review mended was red first, or was seen red with the mended rule taken out again. It took out 51
  rules of `harness-files`, `harness-claude` and the script that reads a file of another host. Nine changes had
  no test at first. Each has one now, or the code it was about is gone.
- Two checks with random input were made for the review and thrown away. 5,000 settings files with a profile
  each, and 5,000 others after the merge: after a write only our keys differ, whatever nobody has a word on is
  named, and `drift` names exactly what `apply` writes. 300,000 orders of declared and held keys: the same set
  is taken or refused either way round, and a narrower layer never brings a table.
- Not tried: a real home, and a real claude, codex or pi.

## Wording for the other files

`MANIFEST.md`, in place of "This is taken over one harness and one host at a time, starting with the Sessions
the daemon starts.":

> It is taken over one host at a time, and that does not wait for vega 1.0 to end there (Slayer, 2026-12-25).
> While both run, the global instruction files are the daemon's, whole, and name no product of ours. A settings
> file that both write is split by keys: each writes its own, the profile names those that somebody else holds,
> and those are no drift. The daemon takes such a file whole when 1.0 has left the host.

`PLAN.md`, step 9, "Decided: the managed configuration of a harness", after "two keys of which one lies below
the other are refused":

> The global layer may have one more table, `[held]`: the keys of a host that somebody else writes, by owner.
> Such a key is neither written nor drift there, and a Session still gets what is declared for it. A key has
> one owner and lies neither above nor below a declared one. Without the table no settings of a host are
> written; an empty one says that nobody else writes.

The same paragraph counts 13 cases of the contract. It has 23.

`PLAN.md`, step 9, "Decided: the global layer maykr ships", in place of "(a hook nobody declared is drift)":

> (a hook nobody declared is drift, unless `[held]` names its owner)

and at its end:

> It names nine keys that others hold while vega 1.0 runs beside maykr: eight of 1.0, and `hooks`.

`PLAN.md`, step 9, "Decided: the take-over of a host's own harness files", in place of the sentence that begins
"Drift is every managed key":

> Drift is every managed key that is missing or changed, every default that is not set, and every key of the
> file that no layer declares and nobody holds, named without its value (it may be a login); a table is looked
> into only where a declared or a held key lies in it, and a changed table or list is shown as its size, not
> its contents.

and in place of the sentence that begins "`~/.claude/CLAUDE.md` is owned whole":

> `~/.claude/CLAUDE.md` is owned whole once a text for the host is declared, and left alone otherwise. That
> text is in no profile file and reaches no Session; the `instructions` of a profile are for Sessions and reach
> no host. The first write leaves what was there as `<file>.before-maykr` for good, an empty file where there
> was nothing.

and in place of the sentence that begins "A file that is not what the program writes":

> A file that is not what the program writes is an error and stays untouched, and so is a link that leads
> nowhere. A link in place of a file that others write into stays, and the file it leads to is written. Before
> the first write everything is read and the lock is taken.

`PLAN.md`, the paragraph "The other writers", in place of "once a layer declares instructions":

> once a text for the host is declared

`PLAN.md`, step 15, after "Needs a hand on a home set up before: ... and `statusLine` inside `[managed]`":

> `[held]` as it is in the shipped file comes with them, before anything is written on a host. Without that
> table maykr writes no settings there.

`PLAN.md`, a new step:

> **A profile names the keys that others hold.** maykr and vega 1.0 share the settings files of the harnesses,
> split by keys. `[held]` in the global profile names the keys of the others, and maykr writes no settings of a
> host whose profile does not have the table. The text of a host's instruction file is apart from the
> instructions of a Session, and the first text maykr replaces is kept for good. Details:
> `docs/build/held.md`.
