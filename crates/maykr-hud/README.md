# maykr-hud

The HUD: the Slayer's browser of the work, in a terminal. It asks the daemon
through its API, with the login of the device (`maykr login`), and nobody
else. When the daemon cannot be reached it says so and shows nothing.

`maykr-hud [--project <key>]`. Not for a session: every key here is the
Slayer's.

| Key | What it does |
| --- | --- |
| `p` `b` `w` `i` `v` `S` | Projects, Beads, Work, Inbox, Briefing, Sessions |
| arrows, `j` `k`, Home, End, wheel | select, or move a text |
| Page Up, Page Down | move the text beside a list |
| Enter, Esc | open the bead, go back one step; among the sessions: go there |
| Tab, Shift-Tab, Enter | on a bead: choose a bead it hangs together with, open it |
| `l` | on a bead: its log |
| `g` `h` | go, hold: shows what it would do, `y` does it |
| `G` `H` | take the go back, take the hold off: the same way |
| `c` `+` `-` | comment, add a label, take one off |
| `a` `d` | in the Inbox or on a bead that is in it: answer, dismiss |
| `o` | open a session to sit at: choose its role, harness and yolo, `y` opens it |
| `n` | a new Project: a path, what the daemon finds there, `y` opens its onboarding session |
| `x` | among the sessions: end the onboarding session of the line, after a `y` |
| `/` `x` `s` space | in the beads: find, all again, closed ones too, fold |
| `r` | read everything anew |
| `q` | quit; the standing HUD starts again at once, as the version installed then |

While the browser runs and another build of it is installed, the head says "a
new version is there". It never starts itself anew. The daemon keeps one
standing HUD on its host: `maykrd hud` goes to it.

What you write, choose or confirm lies as a box over the view. It takes every
key until Esc. A write is shown whole before it is sent, `y` sends it, once.
When the answer to it is lost, the browser says that nobody knows whether it
was done.

## The same in words

The HUD is a view of the CLI: what it shows, a `maykr` command says too. What
follows from the beads, the Inbox and the sessions is worked out in
`crates/maykr-view`, for both. Here are only the colours, the symbols and the
keys; `scripts/check-hud-view.sh` refuses more.

| Here | The command |
| --- | --- |
| the missions | `maykr board`, with `--cleared`, `--single`, `--find <text>` |
| the page of a mission or a task | `maykr show <bead>` |
| its log | `maykr show <bead> --full`, `maykr changes --bead <bead>` |
| Work | `maykr list --fields work` |
| Inbox, Briefing | `maykr inbox`, `maykr briefing` |
| Sessions, Projects | `maykr session list`, `maykr project list` |

`maykr waits` says what stands still and who can help. The whole table is in
`docs/build/hudview.md`.

## Opening a session

`o` has the daemon open a session for you to sit at, in the mux of its role's
Arena. Among the Projects and the sessions it is about the Project of the line
the choice stands on, elsewhere about the open one.

The box asks for three things: the role, the harness and yolo. The roles are
those whose role file has a table `[open]`. What the role file says is chosen
already, so `o` and `y` open the UAC as it is always wanted. Up and down go
from line to line, left and right take another choice. With one choice only,
the box says that it is the only one. Nothing is opened before the `y`.

Then the daemon asks an app of yours to show the session, and the line at the
foot says so: "asked laptop to show it". More than that nobody knows: what an
app shows cannot be read. When no app was asked, the box stays. It says why,
where the session is, and how it ends (`maykr seat leave <seat>`).

A session that is open already is not opened twice: you go to it, and what you
chose does not count. So when an answer is lost, `o` and `y` again do no harm.
One the daemon started by itself is gone to in the same way, and the box says that
it ends with its report. The choice counts for the one session it was made for:
the next box proposes what the role file says, and a session the daemon starts by
itself never runs as you chose.

When the tab of a session is closed in an app, its role is refused for 90 seconds:
the app may still bring it back, and its program works on meanwhile. To end a
session, quit its program or run `maykr seat leave <seat>`.

## A new Project

`n` brings a repository in. The box asks for one thing first: the path of its
checkout on the Arena the daemon onboards in. `~` is your home there. The path
is a line you type in: left, right, Home, End, Backspace and Delete do what they
do elsewhere, a paste goes where the cursor is, and with the control key `a` `e`
go to the ends, `w` takes the last part off, `u` and `k` all of one side.

Enter has the daemon look. It runs nothing of the repository and writes nothing.
What is wrong is said in the box, and nothing opens: no checkout, no remote, a
bare repository. Else the box shows what it found and proposes: the key (what
the ids of an old bead store begin with, else the name of the repository), the
remote (`origin` where there are several), the base, the Arena, whether the old
beads come along, and the harness and yolo of the onboarding session, as for the
UAC. Up and down go from line to line, left and right take another choice,
Enter types in a line. A key you type is looked at by the daemon; one that is
taken is said, and `y` does not count until it is another one. Another Arena is
looked at when you choose it.

`y` opens the onboarding session: the tab `onboard` in the mux session that has
the key as its name, in the checkout itself. An app of yours is asked to show
it, as with `o`. The session holds no seat: every `maykr` command it runs is
yours. The Project comes to be only when you say yes to its `maykr onboard …
--apply`. A box you leave, or a session that ends before that, leaves nothing
behind. Nothing else is asked here: the check command, the secrets and the
alarms are found in the session, with you.

The session is listed among the others (`S`), Enter goes to it, and `x` ends
it, after a `y`. It ends by itself with its last step, `maykr onboard close
<key>`. After that `o` opens the UAC of the new Project.

## All sessions

`S` shows every session the daemon knows, of all Projects: who it is, on which
Arena, what it does, and for how long. What waits for somebody comes first, the
longest before the others. What has ended comes last. Enter has an app of yours
asked to show the session of the line, and the foot says what came of it. An
Arena that does not answer is a line of its own, and is named above the list.
When the session you chose is not listed any more, none is chosen: Enter goes
nowhere until you choose again.

A look at the sessions costs every Arena its time. So the list does not follow
by itself: it is asked for when you open the view, after an opening, after an
Enter, and with `r`. How old it is stands above it.

## Trying it

To try it without an install: `MAYKR_TEST_BD=<work store tool> sh scripts/demo.sh`
in a terminal. It makes a throwaway daemon with one Project full of example
work and opens the browser on it. A session of the PM is open there: `S` shows
it. `o` and `y` open the UAC. No app is connected to the mux of the demo, so
each jump says that nothing was shown, and where the session is. A repository
that is no Project yet lies there too: `n`, the path `~/src/depot`, Enter and
`y` open its onboarding session. In the demo that session is a stand-in which
says yes to everything, so after some seconds the Project `dp` is there with
three old beads, and its session is gone. `q`, and all of it is gone.

## Taken from beads-tui

`NOTICE.md` has the license. Taken and adapted from version 0.5.0 and our
fork of it:

- from `src/ui.rs`: the colours, the panes side by side or one above the
  other, the frame of a pane, the line of keys that can be clicked, the
  sections of a bead;
- from `src/app/edit.rs` and `draw_editor`: the way of a text from typing to
  a review that must be read to its end, and the uncertain write;
- from `src/app/steering.rs` and `src/ui/steering.rs`: preview, confirmation,
  and a new preview when the first one is stale;
- from `src/main.rs`: the set-up of the terminal.

Written anew: the data layer, the state, the tree, the groups of the work and
the tests. Left out: `PLAN.md`, step 12a, says what and why.
