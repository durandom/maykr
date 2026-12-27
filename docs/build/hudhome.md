# Build: hudhome

The daemon keeps one standing HUD on its own host. Branch `b-hudhome`, begun on `9a692f1`. For the
owner the same is told in `docs/port/hudhome.md`. `PLAN.md` and `MANIFEST.md` were not edited; what they
should get is at the end.

## What was built

- **The keeper** (`maykr-daemon/src/standing.rs`), a `Chore` the daemon does between two beats. Every
  ten seconds it asks the mux how the HUD stands, and starts it where that is safe:

      runs              nothing
      ended             start. A restart of the mux's server looks the same: a shell in its place
      gone              it may be a closed tab whose program runs on: wait `HIDDEN_FOR` (90 s), then start
      other tabs there  the same wait, and then it starts beside them
      a HUD there       somebody else's, or its own under another name: start nothing, touch nothing,
                        name the terminal. Told from other tabs by the processes below the terminal
      no answer         start nothing, look again in 30 s

- **The loop** (`maykr-daemon/src/standing.sh`), a `/bin/sh` script in the terminal. It takes every
  `MAYKR_*` variable away, sets `MAYKR_DAEMON` and `MAYKR_HUD_PROGRAM`, and runs the program again
  whenever it ends: one second after exit 0; after a failure in 2, 4, 8, 16, then every 30 seconds, with
  the error and the next try on the screen. Ctrl-C ends such a wait. A run of ten seconds or more sets
  the wait back to two.
- **`Mux::beside`**: the terminals in the place of a Project that are not this mux's and in which a program
  runs, each with its process. One new method with a default that refuses, one contract case, which the
  fake and the real adapter pass.
- **`RexMux::giving_up`**: a start or a forgetting leaves a terminal alone that a restart of the server left
  and in which something other than its shell runs. It only gets another label. The HUD's mux alone does so.
- **The line in the HUD** (`maykr-hud/src/newer.rs`): "a new version is there: q starts it". The file is
  looked at every two seconds, and counts when two looks find the same new one. A HUD started by hand
  says "quit and start again".
- **`maykrd hud`** goes to it. **`maykrd check`** has the line `standing hud`. `hud = false` in
  `daemon.toml` switches it off, `hud = "<path>"` in `tools.toml` names another program than the
  `maykr-hud` beside `maykrd`.

## Decided

- **A mux of its own.** The HUD is kept with a second mux whose namespace is the daemon's with `-hud`
  behind it. The mux of the Projects does not see it, so no list, no limit, no tidying and no check of
  strays needed an exception. `hud@hud` is an address the mux needs for its label. No seat is claimed.
- **The loop is in the shell, not in the daemon.** `q` works while the daemon is down.
- **The daemon notes that it started one** (`standing-hud` in the state directory, empty). Without the
  note a first start does not wait 90 seconds; with it, a daemon that was started again knows that a HUD
  which is gone may have been closed a moment ago. Switched off, the note says that one is to be ended.
- **Time is counted from look to look**, at most ten seconds each: a clock that jumps, or a host that
  slept, does not end the wait early.
- **The mux's server is never started.** Every call of the adapter goes through the two places that
  set `--autostart=false` and `REX_AUTOSTART=0` (`mux-rex/src/tool.rs`), and this path adds none. The
  test over a real server sees the daemon wait while none runs.
- **It waits one second for a server** where a session's mux waits four. A look that hangs is cut off
  after three seconds, twice a minute at most.
- **Reused.** From maykr: the reserved id of the onboarding session, `HIDDEN_FOR`, namespaces,
  `switch_to`, `Chore`. From vega 1.0 nothing: it has no standing HUD.

## Decided (please confirm)

1. The standing HUD is **on** without a line in the configuration.
2. The command is `maykrd hud`, not `maykr hud`: it works only on the daemon's host, and asks the mux
   itself, so it needs no verb of the API and works while the daemon is down.
3. With `hud = false` the daemon ends the HUD it started. It ends no other.
4. Another HUD in its place is `wrong` in the check (exit 1): nothing but a person can end it. A
   `maykr-hud` that is not installed beside `maykrd` is a `note`.
5. Other tabs in the session `hud`, a person's or the agents of a Project with the key `hud`, do not
   matter. The HUD comes back beside them after 90 seconds, also at its first start.
6. The HUD stands on the first Arena in `arenas.toml` that is this host and has a mux.
7. A shell that a restart of the mux's server left in the HUD's tab is closed for the new HUD when it waits
   at its prompt, whatever was typed there before. When a program runs in it, the tab stays, is called
   "yours, where the HUD was", and the HUD opens beside it. For the seats the older rule stands: the next
   start closes such a tab whatever runs in it (`docs/port/tabs.md`). The same switch would do for them.

## How it was tested

- `maykr-daemon/tests/standing.rs`: the keeper over the fake mux, the loop with stand-in programs.
  **Not test first**: keeper, loop and the two settings were written before their tests, which then
  passed at once. So the code was broken on purpose in 15 places, one at a time; each time at least one
  test failed. `maykrd hud` and the check line were written together with their tests.
- `mux-rex/tests/standing.rs`, real mux on a private server: quit and new version, a new daemon, a
  server that goes and comes back, a session `hud` somebody made.
- The rehearsal has a scene with the real browser: new version, `q` (1.4 s), `kill -9` of the daemon,
  switched off. It takes 19 s. All other scenes run with `hud = false`.

## The review

Attacked over the fake, a private server of the mux and a terminal of its own. Each fault below was seen red
before it was mended.

| Found | Mended |
|---|---|
| One variable in the server's environment that is no text stopped `sed` in the loop. The variables of a session stayed, its token too. | The loop reads its environment in the C locale. |
| A start after a restart of the server closed the shell in the HUD's tab, whatever a person ran in it by then. | `RexMux::giving_up`, decision 7. |
| Any tab of a person's in the session `hud` kept the HUD away. With a Project `hud` the check told the owner to close the terminal of an agent. | Only a HUD is in the way. |
| Switched off within the minute after its tab was closed, the HUD was forgotten, and ran on after an undo. | The daemon looks for it until 90 seconds are over. |
| Where the server ignores the hang-up, a loop without its terminal went on for ever. | It ends when it cannot write. |
| With `hud = false` and a long namespace the daemon still said that no HUD can stand. | It says nothing. |
| The way back named one line an older `maykrd` refuses. `hud` in `tools.toml` is the other. | `docs/port/hudhome.md` |
| This note said that the HUD does not find its login where `MAYKR_CONFIG_DIR` moves the home. | Not so: the login never lay there, and the address of the daemon is handed on. The entry is gone. |

Held: no call starts the server. A mux that hangs costs a beat, or the end of the daemon, three seconds at
most; one that answers slowly up to nine, for a look, a look beside and a start. An older daemon does not see
the names `maykr-hud@`: they do not begin as its own do. A start whose answer is lost, or a daemon that dies
in it, brings no second HUD. The line about a new version is one look at the file every two seconds; the same
build installed again counts as new.

**Mutations**: 45, in the keeper, the loop, the script of the mux, the settings, the check and the line in
the HUD. Ten survived at first. For nine a test was added or sharpened (the longest wait, a run of ten
seconds, Ctrl-C, a HUD that was found running and others); the tenth was a test that named the HUD twice.
The five of the two settings were red at once.

## Open

- **Not tried**: a reboot of a host, and a real desktop app that starts the server. Both wait for the
  installation (step 11). The HUD can only come after something started the mux's server.
- A loop that runs keeps its own text and the path it was given. After a change of either, close the
  tab: the new one is there after about 90 seconds.
- A HUD whose terminal a person both renames and moves to another session is found by nobody: a second one
  comes after 90 seconds. Renaming or moving its *tab* changes nothing.
- A close that a later version of the mux keeps for ten minutes can be undone after the 90 seconds: then two
  run, as for every session (`docs/build/mux.md`).
- Two daemons with two namespaces on one server have one session `hud`: the first keeps its HUD there, the
  second says that one is in the way. One with `hud = false` is the way out. Two with one namespace are one
  daemon for the mux, and either may end the HUD of both.
- A namespace that is another daemon's with `-hud` behind it mixes the two. Nobody checks for that.
- A namespace in `daemon.toml` of more than 28 characters leaves no room for `-hud`: the check says so
  and no HUD stands.

## Proposed for `PLAN.md`

> Done, package `hudhome`: the daemon keeps one standing HUD on its host, in the session `hud` of the
> mux. After `q` the installed version starts again; a HUD that runs says when a new one is there.
> `maykrd hud` goes to it, `hud = false` in `daemon.toml` switches it off, `maykrd check` tells how it
> stands. Notes: `docs/build/hudhome.md`, `docs/port/hudhome.md`. To confirm: seven points there.
> At the installation: change over from the hand-made loop, and see it come back after a reboot.

## Proposed for `MANIFEST.md`

In the table of the facades, behind the HUD: "The daemon keeps one standing on its own host. It is no
Session: it holds no seat, no token and no bead."
