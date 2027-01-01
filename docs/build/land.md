# Build: land

The Session of the coordinating role puts a head on the main line itself, and a landing that stands still
says why (bead `maykr-a1q`). Branch `b-land`, begun on `b-ident`. This file stands in for the entry in
`PLAN.md`, which was not edited.

## What was built

`maykr land <bead>`, in the Session of the coordinating role or in the Slayer's terminal:

1. It asks the daemon what may land. The daemon says it only when all of this holds at that moment: a go and
   no hold, the bead open, the latest verdict green for the latest head, and the main line still at the base
   of that verdict. The answer names head, base, the tree that comes out, remote and branch. Saying so, the
   daemon saves the base.
2. It makes what the gate judged, in a repository of its own: the head itself, or the merge. Another tree than
   the daemon named lands nothing.
3. Right before the push it asks once more, and pushes only when the answer is the same.
4. It pushes with `--force-with-lease` on that base: the remote compares and swaps.
5. It asks again, whatever happened. The daemon looks at the remote, writes the fact and closes the bead. When the push did not go
   through, the command tells the daemon what git said.

| What happened | What the command says | What `maykr waits` says | What comes next |
| --- | --- | --- | --- |
| landed, now or before | `landed`, exit 0 | nothing | the bead is closed |
| pushed, and the daemon cannot see it yet | `put on main`, exit 0 | the remote cannot be asked, and why | the daemon sees it later |
| the main line moved | `not_landed`, exit 1 | the gate runs | the gate runs on the new base; green wakes the coordinating role |
| hold, or no go | `not_landed`, with the hold | the landing stands still under it | its end wakes the coordinating role |
| the question before the push gets no yes | `not_landed`, nothing was pushed, and why | the same words | run it again |
| the remote refused, or git has no login | `not_landed`, in git's words | the same words, with `maykr land <bead>` | for the Slayer |
| cut off before the push | nothing | may land, and nobody landed it yet | run it again |
| cut off after the push | nothing | nothing | the daemon sees it by itself |
| another seat asks | `not_coordinator` | | |

- The daemon pushes to no main line. `Forge` has `base` and `standing`, and nothing that lands. Landing is a facade
  of its own, `Lander`, which the daemon is not given.
- `acts_as = "slayer"` in a role file takes the place of `commits_as`, which was never released. It is name and login:
  the Session keeps what the git of its host has for both, and the daemon mints no forge token for it. It is on in
  the shipped `uac.toml` and refused for every other role. What any other Session gets is the same as before.
- The prompt of the UAC, the brief, the hint and the help say the same: land with `maykr land`, never with a push.

## Decided

- **The repository of the landing is a temporary one** (`forge-git/src/land.rs`), made in the temporary directory and
  removed at the end. It borrows the objects of the checkout the command runs in, so little is fetched. The checkout
  is only read: no file, index, branch or object of it changes, and no hook or remote it configures takes part. A
  worktree beside the checkout would have written to it. The checkout itself may be at anything. A kept clone
  would need a place, a lock and care.
  Where the checkout is shallow or partial, or there is none, everything is fetched.
- **No hook runs**, as in the landing before: none of a directory (`core.hooksPath`), and none that stands in the
  user's configuration, which git runs since 2.54. Those are listed and switched off by name for each landing. `repo.rs` makes the commit and the push in both: there is one code that
  reads the porcelain line and the exit code, so a line of the remote about a bypassed rule is no refusal.
- **The login is that of the git in the environment of the command.** Nothing is asked of maykr's variables, so a
  seat taken by hand lands with the login of its terminal. In a Session the command goes past the shims.
- **A merge is by the name that git has**, not by `[author]` of `daemon.toml`. That name stays for the merge the gate
  judges. The two commits differ, so the trees are compared.
- **What may land is known by its base in the ledger.** The daemon looks at the remote in the background only when
  the main line left that base. A cut-off push is found so, also under a hold and when a newer head is at the gate
  already: to write down what landed lands nothing.
- **No login is shown.** What git says goes into the ledger and into `maykr waits`, and git leaves out the password
  of an address but not a token that is its user name. Every reason of the adapter loses what stands before the `@`.
- **Nobody is believed.** Only what is at the remote is a landing. What the command says of a failure is a reason to
  show, and for a refusal a notice to the Slayer, as before. The landing stays asked for.
- **Woken once when it may land after it had to wait.** Whether who is to land knows is a mark of its own in the
  ledger (`told`), not the saved base: a no takes the mark away and leaves the base, and the landings the daemon before
  this had begun have none. That summon has a rule id of its own, `may-land`, and the number of the latest change. Of
  two heads that may land at the same moment the second takes the number before, so each has a summon.
  The rule `landing` is for the first green verdict. A second green verdict for the same head is passed over as
  before, and after a refusal only while the landing is still asked for.
- **`reaction = "land"` in a rule** lands nothing any more. It makes the daemon wake the coordinating role
  (`may-land`) once the head may land.
- **A landing under way blocks no other one.** It did, because the daemon pushed. Now the compare-and-swap decides,
  and a Session that died with a yes in its hand would have stopped all others.
- **`maykr land` exits with 1 when nothing landed.** Before, "asked for" was a success. A Session that reads only the
  exit code must not take a wait for a landing.
- **A head that landed is no error when it is asked for again**, the closed bead included. On a bead that stays open
  for the beads below it, it is not recorded a second time.

## Looked at in `../vega`

`plugins/uac/src/land.rs` and its help. It lands in the UAC's own pane with the user's git, as here. Taken as ideas:
run it again and it looks at what is so; a completed merge is not repeated; the remote is read after the push. Not
taken: it works in the target checkout, which must be clean, holds a receipt file that blocks every other landing
in the repository, and runs install, close and cleanup in the same command. Here the ledger of the daemon is the
receipt, and the rest is the daemon's. No code fits.

## Tests

- `maykr-engine`, `summon/landing.rs`: says what may land and puts nothing there; a cut-off after the push; hold and
  go; a base that moved; one wake; refused and failed tries; a newer head. `flows.rs` kills the daemon after every
  side effect of the flow.
- `maykr-testkit`, `forge_contract.rs`: the contract of `Forge` and `Lander`, for the fake and for git.
- `maykr-forge-git`, `landing.rs`: forward and merge with the user's name and login; the checkout is untouched; no
  hook; another tree; shallow and partial clones; the message about a bypass.
- `maykr-cli`, `cli/land.rs`: the command against the daemon, with a git that fails, is refused, is slow or is cut off.
- `maykrd`, `forge_standin.rs`: over HTTPS with the landing login, another one and none.
- The rehearsal: the daemon's git has a login that can only read, and that login pushed nothing. The landing login is
  in the git configuration of the home of the UAC's Sessions.

## Open

- **Before a daemon with this starts anywhere**: the git in the environment of the UAC's Sessions needs a login
  that may move the main line, and a name. The daemon's own git still needs to read the remote. Its login that may
  write can go.
- **A Project that exists has a role file of its own.** Without `acts_as = "slayer"` in it the UAC lands with the
  App's token, and the forge refuses that where the main line is protected. The old key is refused when read.
- **A Session of the UAC that runs while the daemon is changed** keeps the environment it was started with: its git
  still asks maykr for a token and gets a no, which says to end the Session. End those Sessions with the change. One
  that is started anew has the login.
- A Project whose rules name another coordinating role and that still has the shipped `uac.toml` is refused when it is
  read, with the line to take out: only that role may act as the Slayer.
- Between the last question and the push there is a moment in which a hold comes too late. It is the time of one push.
- Who was told that a head may land and never lands it is not woken again. `maykr waits` shows it, and the UAC reads
  that on every wake.
- When only git failed in the Session, nobody can see that the reason is gone: the coordinating role is not woken for
  it. `maykr waits` keeps the reason and the command.
- A bead that is closed by hand before the daemon saw its head on the main line gets no landing fact.
- The repository of the landing does not see what only the checkout configures: a helper in its `.git/config`, or an
  `includeIf "gitdir:"`. Login and name have to be in the configuration of the user.
- A credential helper that asks at the screen, as that of a system keychain can, answers nobody in a Session of the mux.
  The command then ends after two minutes and says that git did not come back. Apple's git has such a helper in its
  own configuration, before the user's. An empty `helper =` line before the user's own one drops it. The stage of the
  rehearsal does so.
- A command that is killed leaves its temporary directory `maykr-land-*`. It holds no secret.
- Merges of a landing are not signed, also where the host signs every commit.
- The git of the UAC's host must know `merge-tree --write-tree` (2.38) for a merge. An older one says so and lands
  nothing. Two gits that merge differently give another tree, and that lands nothing either.
- Projects without a remote or with several repositories, and pull requests, are not in this.
