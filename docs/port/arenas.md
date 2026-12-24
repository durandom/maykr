# A second Arena

What the branch `p-arenas` builds, so that sessions can run on another host than the daemon's.
Written for `PLAN.md` and `MANIFEST.md`, which this branch does not touch: the wording proposed
for both stands at the end.

## 1. Which way a call came

Before this, `trust = "none"` and `listen` were refused together. So the factory, which runs
with `none`, could not have a session on another host: it cannot fetch its brief.

Done: every call says which way it came, `CameFrom::Socket` or `CameFrom::Network`, in the
`Credentials` that go to `Api::identify`. The daemon's listener sets it. With `trust = "none"` a
call without a token is the Slayer only by the socket in the daemon's home. Over the network the
rules are those of `trust = "login"`: no token is nobody, and a token is what it stands for.
`trust = "none"` and `listen` may now stand in one file.

Decided (please confirm): this turns one invariant of the manifest and one decision of step 12e.
It opens less than vega 1.0, which had no such rule, and nothing that was closed under `login`.

Decided: the kind of the listener says which way a call came, never the address of the caller.
TCP on the loopback address is the network too: whatever forwards to it may come from anywhere.

Decided: what nobody said the way of came over the network. A line on the wire has no word for
it, and a line that has one is refused.

What follows for people:

- From another host the Slayer comes through ssh as the daemon's user, or logs in.
- A session on another host that drops its token is nobody.
- A session on the daemon's host that drops its token still is the Slayer, as in step 12e.
