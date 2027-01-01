# Build: hudtruth

The HUD says only what is so. Branch `b-hudtruth`, begun on `a3d44aa` (the lab branch of the HUD) with
`main` at `bae6e7d` merged into it, without a conflict. `PLAN.md` and `MANIFEST.md` were not edited.

## What was built

- **`maykr agreed <bead>`** (`maykr-cli/src/agreed.rs`). It asks for the bead and writes `agreed.text` on
  it with the update request there is: a fingerprint of title, description and acceptance. The function
  is `maykr_core::agreed::fingerprint`, the digest the previews have already; the HUD calls the same one.
- **The HUD compares** (`next.rs`, `Agreed`). "ready for your go" in green needs a mark that fits, on the
  mission and on every open task below it. Else the list says "6 tasks, not discussed yet" (muted) or
  "6 tasks, changed since you agreed" (yellow). The page and the go box have it as a warning. Such a go
  asks once more before it is given, as one on a plan with gaps does; it is never refused.
- **Closed is done.** A reply or a notice on a closed bead is dropped where the HUD reads the Inbox
  (`daemon.rs`, `waiting`), so no list, count or key knows of it. The log of the bead still shows it.
- **A notice has a mark of its own** (U+F01EE, blue) in the cell before the state, on the bead and on the
  mission above it. The state, the section and the next step stay what they are. The page has the text
  under NOTICE, and `d` puts it away.

## Decided

- **The mark comes first, then the gaps.** A plan nobody talked through says "not discussed yet", also
  where it has gaps; an agreed plan with gaps says "plan has gaps". The page names both.
- **The mission without a mark is "not discussed yet"**, whatever its tasks carry. With one: a task whose
  text changed comes before a task that is not read, and that before a task without a mark.
- **Which texts are read.** The rows of a list carry none. In a layer the HUD now reads, beside the
  missions, every open bead that has no go and what lies below it. To pay for that it reads a bead again
  only when it changed: the reading of a Project says which beads did (`Snapshot::touched`). Until a
  changed text is read again the list shows the number of tasks and no claim.
- **What changed while the list did not speak of it is forgotten** (found in the review): a text that
  changed under a go was taken for the agreed one once the go was taken back.
- **Replies are notices.** The hand is for questions, permissions, logins and agents that wait to talk. A
  reply asks for nothing either.
- **The card of the Project** is no work and has no state. With a notice on it, it has a line of its own
  (`State::Notice`), in place of the hand it had. It does not count among the open skirmishes.
- **A single task with a notice is shown although the skirmishes are folded**, else nobody would see it.
- **A question about a closed bead** counts at the top and `i` goes to it; the mission stays done. The
  daemon closes no bead with an open question below it, so this is one that was asked afterwards.
- **`agreed` is for both**, not for agents alone: the daemon takes the update from the Slayer too, and the
  CLI decides nothing about who calls. Nothing checks which role marks.
- **The message to an agent opened to plan with the Slayer** names `maykr agreed`. Without it no agent
  would know of the command.
- **The Inbox view and the list of Projects** of the browser outside a layer still count notices: they
  show the Inbox as the manifest has it. Those on closed beads are gone there too.

## Looked at in vega 1.0

- `docs/design/theme-symbols.md`: the symbol for unread notifications, taken over.
- `docs/design/notify.md`: an ask is resolved when its bead closes, and progress is no ask. The same two
  rules as here. Its code lives on another store and was not taken.
- Nothing there marks a plan as agreed to.

## Open

- Beads agreed to before this have no mark and say "not discussed yet" until an agent marks them.
- The texts of the roles and the brief do not name `maykr agreed` yet; only the message above does.
- A notice in a Project that is not open shows nowhere in the top line of a layer. A small quiet count
  would fit there, if the Slayer misses it.
- A notice on a closed bead stays in the daemon's Inbox until `maykr dismiss <bead>`. The daemon could put
  it away when the bead closes.
- An open question about a closed task of an open mission counts at the top and `i` reaches it, but the
  line of the mission shows no hand for it.
- A text the daemon refused to give is asked for again only with the next change in the Project. Until
  then the list makes no claim.
- The first look at a Project reads each of those beads one after the other. With many beads without a go
  the claims come in one by one.
