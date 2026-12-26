# Onboard a repository

For an agent in the checkout of a repository that shall become a Project: in the onboarding
session the daemon opened (`maykr-hud`, or `maykr onboard open <path> --apply`), or opened by
hand. You hold no seat: the daemon takes what you run for the Slayer's own. So one rule holds
from here on: you show a preview, and only the Slayer applies a go. `maykr guide no-seat` has
the rule in full. In the onboarding session your first message names what the Slayer chose:
key, remote, base, old beads or not. Use these values, and do not ask for them again.

1. Run `maykr onboard`, in the session with the flags of your first message. It writes nothing.
   It shows the Project this checkout would be, and what is still missing.
2. Choose the check with the Slayer: the one command that must pass before work lands. Look at
   the files under `signs` and at what the repository's own CI runs, and propose one command.
   Never guess it. The daemon runs it by /bin/sh in a clean tree, with its own PATH and no
   other variable of this shell. The line below only takes the variables away: it keeps your
   PATH and this tree. Say so when the check needs a variable, a file that is not committed,
   or a program the daemon's PATH may not have. Try it when the Slayer named it, not before:
   `env -i PATH="$PATH" /bin/sh -c "<command>"`
3. Run `maykr onboard --check "<command>"` with the same flags and show the preview. With the
   old beads the line carries `--adopt-from <directory>`: the preview counts them, and the one
   `--apply` brings the Project and its old beads. On the Slayer's yes run the command line the
   preview gives, the one that ends with `--apply`. If the daemon refuses, say why and stop.
4. Read the repository's own instruction files for agents: `AGENTS.md`, the file of that kind
   your harness reads, and the files they include. Where they send an agent to the tool of the
   old store, or to other tooling for tasks, propose the change to `maykr`, and keep it short:
   `maykr guide` for the ways, `maykr ready` for what can start, no word of the old tool. Show
   the diff. On the Slayer's yes commit it on a branch of its own. Never push without a yes for
   that one push. Where no file sends anybody anywhere, change nothing.
5. Write the status card of the Project with the Slayer: what it is, where it stands, what
   comes next. `maykr briefing` names the command that writes it.
6. If the Slayer wants work planned now, keep it small. A bead stands alone: whoever does it
   has not read this chat. `maykr create task "<title>" --description "<why and what>"`
   To start it run `maykr go <bead>` and show the preview. Stop there: the Slayer types the
   `maykr apply` it names, or gives the go in `maykr-hud`. You never run `maykr apply`. The yes
   of step 3 was for the Project, not for the go.
7. Say how it goes on: `maykr open uac` opens the UAC to talk to; the Slayer runs it, or
   presses `o` in `maykr-hud`. Then end, in the onboarding session: `maykr onboard close <key>`.

With more than one Project every command that is about beads needs `--project <key>`. Do not
work on a bead here: the daemon wakes the UAC for that. `maykr briefing` says how it goes.
