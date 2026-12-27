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
      taken by others   start nothing, touch nothing, name what is there
      no answer         start nothing, look again in 30 s

- **The loop** (`maykr-daemon/src/standing.sh`), a `/bin/sh` script in the terminal. It takes every
  `MAYKR_*` variable away, sets `MAYKR_DAEMON` and `MAYKR_HUD_PROGRAM`, and runs the program again
  whenever it ends: one second after exit 0; after a failure in 2, 4, 8, 16, then every 30 seconds, with
  the error and the next try on the screen. Ctrl-C ends such a wait. A run of ten seconds or more sets
  the wait back to two.
- **`Mux::beside`**: which terminals in the place of a Project are not this mux's. One new method with a
  default that refuses, one contract case, which the fake and the real adapter pass.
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
4. A place that is taken is `wrong` in the check (exit 1): nothing but a person can end it. A
   `maykr-hud` that is not installed beside `maykrd` is a `note`.
5. A person's own tab beside the standing HUD is left alone. If the HUD's tab is then closed, the HUD
   does not return until that tab is closed too.
6. The HUD stands on the first Arena in `arenas.toml` that is this host and has a mux.

## How it was tested

- `maykr-daemon/tests/standing.rs`: the keeper over the fake mux, the loop with stand-in programs.
  **Not test first**: keeper, loop and the two settings were written before their tests, which then
  passed at once. So the code was broken on purpose in 15 places, one at a time; each time at least one
  test failed. `maykrd hud` and the check line were written together with their tests.
- `mux-rex/tests/standing.rs`, real mux on a private server: quit and new version, a new daemon, a
  server that goes and comes back, a session `hud` somebody made.
- The rehearsal has a scene with the real browser: new version, `q` (1.4 s), `kill -9` of the daemon,
  switched off. It takes 19 s. All other scenes run with `hud = false`.

## Open

- **Not tried**: a reboot of a host, and a real desktop app that starts the server. Both wait for the
  installation (step 11). The HUD can only come after something started the mux's server.
- A loop that runs keeps its own text and the path it was given. After a change of either, close the
  tab: the new one is there after about 90 seconds.
- The loop takes `MAYKR_CONFIG_DIR` away too. Where it moves the home, and `trust` is not "none", the
  HUD looks for the login in the usual place.
- A Project with the key `hud` would share the session of the mux with it, and the HUD would then find
  its place taken when it has to be started anew.
- A namespace in `daemon.toml` of more than 28 characters leaves no room for `-hud`: the check says so
  and no HUD stands.

## Proposed for `PLAN.md`

> Done, package `hudhome`: the daemon keeps one standing HUD on its host, in the session `hud` of the
> mux. After `q` the installed version starts again; a HUD that runs says when a new one is there.
> `maykrd hud` goes to it, `hud = false` in `daemon.toml` switches it off, `maykrd check` tells how it
> stands. Notes: `docs/build/hudhome.md`, `docs/port/hudhome.md`. To confirm: six points there.
> At the installation: change over from the hand-made loop, and see it come back after a reboot.

## Proposed for `MANIFEST.md`

In the table of the facades, behind the HUD: "The daemon keeps one standing on its own host. It is no
Session: it holds no seat, no token and no bead."
