# Port: tabs, the opener and the HUD on a home that is there already

What a person reads before the first install of the maykr that keeps every Project in one session of the
mux. First what is different, then the steps on the host in their order, then the settings of the app, the
twelve looks only a person can take, and what is known not to work.

A host that has the tabs already and no guard yet needs none of these steps, but those in `docs/port/guard.md`,
"From the tabs version to the guard".

The rehearsal played all of it with stand-ins (`docs/build/rehearse.md`). No real app and no real model was
part of that.

## What is different

- **One Project is one session of the mux, and every agent of it is a tab there**: `uac`, `pm`,
  `sentinel wd-12`. The session has the name of the Project.
- **You open a session from the HUD with `o`.** A box asks for the role, the harness and yolo. What the role
  file proposes is chosen already, and `y` opens it. In the shell: `maykr open` lists what can be opened,
  `maykr open uac` opens it. `u` in the HUD and `maykr seat open` are gone; the old command names the new one.
- **The UAC and the PM can be opened**, and every role with one seat for the Project whose file has a table
  `[open]`. The UAC is proposed with yolo, the PM without.
- **`S` in the HUD shows every session of every Project.** Enter goes to one, and so does
  `maykr session switch <seat>` in the shell. To go there means that your app is asked to show it. When none
  is connected you are told where the session is.
- **A role that has a session of the daemon's own already is not started twice.** You are taken to the one
  that runs, and told that it ends with its report.
- **A session that is stopped leaves nothing**: no tab and no directory.
- **Every session on claude asks a guard before each command**, with yolo and without. It refuses what destroys and
  cannot be brought back (`docs/port/guard.md`). Without its tool on an Arena no session starts there: step 9
  places it.
- **The mux shows you another session only when you ask for it.** Which of your apps follows is the line
  `apps` in `daemon.toml`. Without it all of them do.

## The steps on the host

Each daemon refuses files of the other, and the new one does not see a session of the old one. So
everything between step 3 and step 9 is done in one go, with no daemon running. Of the names below,
`<project>` is the key of a Project and `<arena>` the name of an Arena in `arenas.toml`.

1. **Build** the new programs. Do not put them in their place yet.
2. **Give back every seat you opened**, with the programs that are there now, for each Project:

   ```
   maykr seat leave --project <project>
   maykr session list
   ```

   Wait until the list shows none that runs. A session that is ended while it works counts as crashed: its
   seat gets a new one after the install.
3. **Stop the daemon**, before it starts another session:

   ```
   maykrd service stop
   ```

   A daemon that was started by hand in a terminal ends there with Ctrl-C.
4. **Close what is left of the old sessions**, in the app. They are the sessions of the mux whose names begin
   with `maykr/`. This lists all there are:

   ```
   rex ls
   ```

   On every other Arena the same. A session of the old form that is still open stops the new daemon on that
   Arena: it starts, stops and types nothing there, and its log and `maykrd check` name the tab to close.
5. **Run the script** `scripts/before-tabs.sh` of the checkout the new programs were built from. It needs
   nothing else of that checkout, so on another host a copy of the file will do:

   ```
   sh scripts/before-tabs.sh
   ```

   What it does stands below. Read its lines: each file it changed is named, with the old value of `yolo`
   and the new one. A line that begins with `BY HAND` is yours to do.
6. **On every other Arena** remove the directories of the old sessions there. `<work>` is the line `work` of
   that Arena in `arenas.toml`:

   ```
   rm -r "<work>/<project>/sessions"
   ```

7. **Say which app follows you**, when not all shall. In `daemon.toml`, above its first table:

   ```toml
   apps = ["<label of the app>"]
   ```

   The label is the one the app has at the mux. Step 8 prints the labels of the apps that are connected.
8. **Put the new programs in their place and check**, while the server of the mux runs. The check asks it now.

   ```
   maykrd check
   ```

   It names every file and line that is still wrong; put it right and run it again. As long as it names a
   problem, do not start the daemon: what cannot be put right now is a reason for the way back below. Two lines are
   exceptions, since only a daemon that runs can put them right, in step 9: `guard: … is no program`, on this
   host and on every other Arena, and `the program behind the shims, …, is not the guard of this release` on another
   Arena where the daemon places `maykr`. Look at three lines besides: `opened by hand` names `uac` and `pm`, `to show a session` names your app as connected,
   and the line about roles without checks says what you expect.
9. **Start the daemon**: `maykrd service start`. **Then place the guard's tool at once**, on every Arena. Where the
   daemon places `maykr` on another Arena, that comes first: the program beside it asks the guard.

   ```
   maykr tool upgrade maykr --arena <arena>
   maykr tool upgrade dcg
   maykrd check
   ```

   It is fetched from its release page. The check now says for each Arena "the guard answers: dcg 0.18.1 …" and
   names no problem. Until then nothing starts there: a summon that waited is tried three times in a quarter of an hour,
   and then you get a notice.

   Close every HUD that is open and start it again: an old one
   does not know the keys.
10. **Take the twelve looks** below.

### What the script of step 5 does

It is for a home in the usual place. One that was moved is named as the daemon knows it, by
`MAYKR_CONFIG_DIR` and `MAYKR_STATE_DIR`. It writes in those two directories, beside the first one, and where
a link in it leads. It uses nothing but the tools of the system.

1. It ends at once when a daemon runs over the home, or when it ran already.
2. It copies the configuration to `~/.config/maykr.before-tabs`. Of a link the copy holds the file it leads to.
3. In every role file the line `yolo` of before goes, with the comment maykr shipped above it. A role with one
   seat for the Project gets `[open]` as its last table: `yolo = true` for `"opened"`, `yolo = false` for
   `"never"`. Without the old line only `uac` and `pm` get it, as maykr ships them: the UAC with yolo, the PM
   without.
4. `harness/claude.toml` gets `statusLine`, `[tiers]` and `[held]`, each where it lacks it.
5. The directories of the old sessions on this host go.

Everything else in these files stays as it was written, comments and order too, and a file that is as it should
be is not touched. A file is changed in one step, so an interrupted run leaves none half-written: run the script
again, and it goes on. The first copy is kept.

- **After it the UAC is proposed with yolo**, unless its file said `never`. That holds for a file without the line,
  too, where an opened UAC asked you until now: the script says `was: no line yolo`. If you want to be asked,
  write `yolo = false` below `[open]` in `uac.toml`. In the box you can change it each time.
- What `[tiers]` and `[held]` mean stands in `docs/port/tiers.md` and `docs/port/beside.md`. Look at the three
  models: they are those maykr ships.
- A Project whose `uac.toml` was written by a person and names no tier or model runs on the model the harness
  takes by itself, as before.
- `maykr-statusline` has to lie beside the `maykr` that `tools.toml` names (`docs/port/config.md`). Without it a
  session has no line at its foot, and nothing else is different.
- `roles/sentinel.toml` may get `yolo = ["codex"]` below `[harness]`. Nothing needs it before codex is there.

### The way back

Leave every seat, stop the new daemon, and close the tabs it made: the old daemon does not see the new form either.
Then, for a home in the usual place:

```
mv ~/.config/maykr ~/.config/maykr.after-tabs
mv ~/.config/maykr.before-tabs ~/.config/maykr
rm -f ~/.config/maykr.before-tabs.unfinished
```

and put the old programs back. The ledger is read by both: the old daemon passes over what it does not know. The
directories of the old sessions are gone, and nothing needs them. Where the configuration or a file in it was a link,
it is a file now, and what the link led to is still the changed one: `~/.config/maykr.after-tabs` has the links.

## To set once in the app

- "Let agents name sessions": **off**. Otherwise a harness renames the session of a Project, and the next start
  makes a second one beside it.
- "Closing last tab": **keep the session**. Then a Project's session stays when its last agent ends.

## What to know when you use the tabs

- **You may rename a tab and move it to another session.** Nothing reads either. Do not rename the *pane* of an
  agent, whose long name begins with `maykr@`: the daemon knows its sessions by it alone.
- **To end a session, quit its program or run `maykr seat leave <seat>`** (an onboarding session:
  `maykr onboard close <key>`). When you close its tab in the app instead, the mux hides it for a minute, so that
  you can undo the close, and its program works on. The daemon cannot see it then. It gives the seat no other
  session for 90 seconds, and says so when you open the role again. The same holds after a restart of the server
  of the mux.
- **When the daemon closes a tab you look at**, five seconds after the report of its agent, the app shows the
  tab beside it, and that may be another agent. What you type next goes there.
- **A tab that a restart of the mux's server brings back under an agent's name** holds a plain shell. It is the
  daemon's: the next start of that seat closes it, whatever runs in it by then.
- **`maykr notes` is a fine name for a tab of yours, `maykr@notes` is not.** A name that begins as the daemon's
  do and is none of its own stops everything on that server. The log, `maykr waits` and `maykrd check` name the
  tab.

## The twelve looks

Two apps are open: the one on the daemon's host, called `desk` here, and the one you work at, `laptop`.
`daemon.toml` names `laptop`, and a Project has a UAC that runs. Take them in this order: nothing after 1 and 2
is worth much before those two pass. What each outcome means for the program is in `docs/build/mux.md`, "What
only eyes can prove".

1. **Who is connected.** `maykrd check` says "to show a session, the apps named are asked: laptop (connected)" and
   "connected and not asked: desk". If `laptop` is "not connected" while it is open, its label is another one.
2. **The jump.** Press `o` and `y` in the HUD, with another tab in front. `laptop` shows the tab of the UAC, the
   next keys land in it, `desk` does not move, and the foot of the HUD says "asked laptop to show it". If it says
   so and the app did not move, stop here: the jump does not work, and everything else does.
3. **From another Project.** The same while `laptop` shows the session of another Project: it changes both the
   session and the tab.
4. **The name of the tab.** With the harness running it still says `uac`.
5. **Tabs that come and go.** Agents start and stop in the session you look at, in other tabs, and the first
   agent of another Project starts. What you look at does not change. Then the agent whose tab you look at is
   stopped: see where your keys go.
6. **The daemon's own look.** Watch the app for a minute while the daemon runs: nothing comes to the front, no
   terminal changes its size, no visitor shows up in its lists.
7. **A tab you close.** Note the process of an agent (`ps`), close its tab with the key of the app, and look at
   `S` and at the process. When the process runs on, the role is refused for 90 seconds and no second agent
   starts. Undo the close within the minute: the session is back in the list. Then the same with the whole session
   of a Project.
8. **An app that is gone.** Close the lid of the laptop. Within a minute `maykrd check` says "laptop (not
   connected)", and a jump says the same.
9. **Another Arena**, once there is one. Enter on a session there: with `laptop` connected to the mux of that host
   under the same label it goes there, else the HUD says that it is not connected.
10. **The long name of the pane.** Is it shown, and does it disturb?
11. **A tab of your own.** Call a terminal in a Project's session `maykr notes`: everything goes on, and it stays
    when the agents are stopped. Call it `maykr@notes`: `S` says that the Arena lists no sessions and names the tab.
    Give it another name, and the list is back.
12. **A copy of a tab.** If the app can duplicate a tab, duplicate an agent's and look at its name with
    `rex block ls -A`. With the same name it counts as the agent's and is closed with it.

And two things to look at in passing: the dim view beneath a box, in the colours of your terminal, and the way back
from an agent to the HUD, for which the app has its own key or its list of sessions.

## Known not to work yet

- **Nobody can say that an app shows a session**, only that it was asked. No real app was ever asked.
- **The harness is claude.** codex and pi are not offered: their packages come later. The box shows that there is
  one to choose.
- **The guard against destructive commands has holes** (`docs/port/guard.md`, "What it does not see"), and that a real
  claude asks it was not seen yet. What it lets go, a session with yolo can do as far as its account can. A session
  you gave a seat with `maykr seat take` has no guard.
- **`S` does not follow by itself.** It is asked for when you open the view, after an opening, after Enter, and with
  `r`. How old it is stands above it.
- **How a session runs that was open before is not said**, neither its harness nor yolo.
- **`maykr waits` has no line for the 90 seconds.** The refusal and the log say it.
- **Esc does not leave the box while an opening is on its way**, for up to 110 seconds when the daemon says nothing.
- **A session on another Arena can be shown only by an app that is connected to the mux of that host.**
- **At most 64 tabs in a Project**, unless the server of the mux is started with another limit.
- **Before you give a role another mux** (`mux` of its Arena, or another Arena on the same host), stop its
  sessions. The daemon looks for them in the new one only and starts a second session after 90 seconds.
- **Two daemons on one server of the mux stop each other's sessions**, unless `namespace` in their `daemon.toml`
  differs.
- **The onboarding session of a new Project holds no seat** (`n` in the browser, `docs/port/newproject.md`). Its
  tab is `onboard` in the session that has the key as its name, before there is a Project of that key. No mail
  reaches it, `maykr seat leave` does not end it (`maykr onboard close <key>` does, and `x` in `S`), and what it
  runs is the Slayer's own: nothing but the guide holds it to showing a preview first. With a trust model each of
  those steps becomes a confirmation in the browser.
- **A real harness was never started in an onboarding session.** How its own question about a directory it has
  not seen looks in the tab is not known.
- **The key of an onboarding session cannot be changed while it is open**: the session of the mux has it as its
  name. End it and open it again.
