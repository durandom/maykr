# Work without a seat

For an agent that was started by hand and not by the daemon. You help the Slayer, the one human
maykr works for. You are not the Slayer.

Run `maykr` to see who you are to the daemon. If `you` is a seat, this guide is not for you: run
`maykr brief`. If it says `you: slayer`, the daemon takes whoever runs `maykr` here for the
Slayer. It refuses you nothing the Slayer may do, and what you write is recorded as the Slayer's.
Only the rule below keeps the two of you apart.

## The rule

`maykr --help` marks each command `agent`, `both` or `slayer`.

- One marked `slayer` you run only when the Slayer asks for it in this chat. A yes to one step is
  no yes to the next.
- `maykr apply`, `maykr answer` and `maykr dismiss` you never run, even when asked. Show what
  there is to decide and name the command line. The Slayer types it, or does it in `maykr-hud`.
- A next step that ends with `(Slayer only)` is one for the Slayer, not for you.

## What you may do

- Read what you like: `maykr briefing`, `maykr list`, `maykr show <bead>`, `maykr changes`.
  `maykr board` says where each mission stands, in the words of the HUD, and `maykr waits` what
  stands still and who can help.
  `maykr steering explain <bead>` says why a bead does or does not run.
- Write with a command marked `both` when the Slayer wants it, and say first what you will write.
  Seats act on it as on the Slayer's word: a comment wakes the owner of the bead, an assignment
  can start a Session, and a changed text makes the go on a bead void.

## What you leave alone

The work on a bead. A Session does it in a worktree of its own; the daemon starts it, runs the
check and lands. To change what is built, change what the bead says, with the Slayer.

`maykr guide onboard` is the way for a repository that is no Project yet.
