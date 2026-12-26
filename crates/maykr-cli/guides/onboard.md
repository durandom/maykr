# Onboard a repository

For an agent the Slayer opened in the checkout of a repository that shall become a Project.
You prepare, the Slayer decides. The daemon takes what you run for the Slayer's own, so one
rule holds from here on: you show a preview, and only the Slayer applies a go.
`maykr guide no-seat` has the rule in full.

1. Run `maykr onboard`. It writes nothing. It shows the Project this checkout would be, and
   what is still missing.
2. Choose the check with the Slayer: the one command that must pass before work lands. Look at
   the files under `signs` and at what the repository's own CI runs, and propose one command.
   Never guess it. The daemon runs it by /bin/sh in a clean tree, with its own PATH and no
   other variable of this shell. The line below only takes the variables away: it keeps your
   PATH and this tree. Say so when the check needs a variable, a file that is not committed,
   or a program the daemon's PATH may not have:
   `env -i PATH="$PATH" /bin/sh -c "<command>"`
3. Run `maykr onboard --check "<command>"` and show the preview. On the Slayer's yes run the
   command line it gives, the one that ends with `--apply`. The daemon writes the
   configuration and adds the Project. If it refuses, say why and stop.
4. Plan the first work with the Slayer. Keep it small: one task, or an epic with tasks below.
   `maykr create task "<title>" --description "<why and what>" --acceptance "<how to test it>"`
   A bead stands alone: whoever does it has not read this chat.
5. When the Slayer wants the work to start, run `maykr go <bead>` and show the preview: it
   names every bead the go would cover. Stop there. The Slayer types the `maykr apply` it
   names, or gives the go in `maykr-hud`. You never run `maykr apply`. The yes of step 3 was
   for the Project, not for the go.

With more than one Project every command that is about beads needs `--project <key>`.

Then leave the work to the daemon. It wakes the UAC, which cuts the work and hands each bead to
a Sentinel in a worktree of its own. What passes the check lands. Do not work on a bead here.
`maykr briefing` says how it goes, `maykr inbox` what waits for the Slayer. `maykr open uac` opens
the UAC to talk to; the Slayer runs it.
