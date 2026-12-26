# Onboard a repository

For an agent in the checkout of a repository that shall become a Project: in the onboarding
session the daemon opened (`maykr-hud`, or `maykr onboard open <path> --apply`), or opened by
hand. You hold no seat: what you run counts as the Slayer's own. So one rule holds: you show a
preview, and only the Slayer applies a go (`maykr guide no-seat`). In the onboarding session your
first message names what the Slayer chose: key, remote, base, old beads or not. Use it, and do
not ask for them again.

1. Run `maykr onboard`, in the session with the flags of your first message. It writes nothing,
   and shows the Project this checkout would be and what is missing.
2. Choose the check with the Slayer: the one command that must pass before work lands. Look at
   the files under `signs` and at its CI, and propose one. Never guess it. The daemon runs it
   in a clean tree, with its own PATH and no other variable of this shell. Say so when it needs
   a variable, a file that is not committed, or a program the daemon's PATH may not have. When
   the Slayer named it, not before, try it. It proves less: it keeps your PATH and this
   tree: `env -i PATH="$PATH" /bin/sh -c "<command>"`
3. Run `maykr onboard --check "<command>"` with the same flags and show the preview. With the
   old beads the line carries `--adopt-from <directory>`: the preview counts them, and the one
   `--apply` brings the Project and its old beads. Where `help` begins with old ids that have
   another word than the key, ask which key it shall be, and show the preview with the other
   `--key` if they want it: it cannot be changed later. On the Slayer's yes run the command line
   the preview gives, the one that ends with `--apply`. If the daemon refuses, say why and stop.
4. Read the repository's own instruction files for agents: `AGENTS.md`, the file of that kind
   your harness reads, and the files they include. Where they send an agent to the tool of the
   old store or to other tooling for tasks, propose a short change: `maykr guide` for the ways,
   `maykr ready` for what can start. If none does, change nothing. See `git status` first. Never
   stash, reset or clean, and ask where such a file has changes of the Slayer's. Around a `.bare`
   go to the worktree of the base. Show the diff. On the Slayer's yes commit it on a branch of
   its own, name the files you changed in the commit, and go back to the branch that was there.
   Never push without a yes for that one push. For a main line that takes no push, offer to push
   the branch, and never go around it.
5. Write the status card with the Slayer: what the Project is, where it stands, what is next.
   `maykr briefing` names the command that writes it. Of several Projects name one: `--project`.
6. Is work to be planned now? `maykr create task "<title>" --description "<why and what>"`, for
   one who has not read this chat. Then `maykr go <bead>`: show the preview and stop. The Slayer
   types the `maykr apply` it names, or gives the go in `maykr-hud`. You never run `maykr apply`.
   The yes of step 3 was for the Project, not for the go. Do no bead's work here.
7. `maykr open uac` opens the UAC to talk to; the Slayer runs it, or presses `o` in `maykr-hud`.
   Opened by the daemon, end with `maykr onboard close <key>`: the key of your first message.
