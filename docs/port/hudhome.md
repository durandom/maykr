# Port: the standing HUD (`hudhome`)

The HUD is there because the daemon is there. You do not start it. How it was built stands in
`docs/build/hudhome.md`.

## How it behaves

- On the daemon's host the mux has a session `hud` with a tab `hud`, and `maykr-hud` runs in it.
- `q` ends it, and within two seconds the version that is installed by then is there. When a new one is
  installed while it runs, its head says "a new version is there: q starts it". It never restarts by
  itself.
- When it fails, the error stays on the screen. It is tried again after 2 seconds, then 4, 8, up to 30.
  Ctrl-C tries at once.
- After a restart of the daemon it is the same one. After a restart of the mux's server or of the host
  it is back within about ten seconds of the server's start, thirty at most. The daemon never starts
  that server: on macOS the desktop app does.
- When you close its tab, a new one comes after about 90 seconds. The mux keeps a closed tab for a
  while, so that you can undo it, and two HUDs would run otherwise.
- Tabs of your own in the session `hud` do not matter. A HUD you start by hand elsewhere is not touched; one
  you start in the session `hud` keeps the daemon's away once that is gone.
- After a restart of the mux's server a plain shell sits in the HUD's tab for some seconds. Do not work there:
  the HUD takes its place. When a program runs in it by then, the tab is left to you under another name.

## Going to it

    maykrd hud

on the daemon's host, outside any Session. An app of yours shows it. `maykrd check` says how it stands,
in the line `standing hud`.

## Changing over from the hand-made loop

As long as your loop runs in the session `hud`, the daemon starts nothing there and `maykrd check` says what
to close. In another session it is not seen: then two HUDs run until you end yours.

1. Install `maykr-hud` beside `maykrd`, or name it in `tools.toml`: `hud = "<absolute path>"`.
2. Start the new daemon. `maykrd check` names the terminal of your loop.
3. Close that tab. After about 90 seconds the daemon's own HUD is there.
4. Take the loop out of wherever you started it from.

## The way back

    hud = false

in `daemon.toml`, before the first `[table]`, and start the daemon again. It ends the HUD it had
started, and no other. Then start your loop as before. An older `maykrd` does not know the line and
refuses its file, and so with `hud` in `tools.toml`: take both out before you go back to one. It leaves a HUD
that stands alone, so switch it off first, or close the tab `hud` by hand.
