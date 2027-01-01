# Build: ident

The commits of a Session are by the name its Project gives, and by nobody else's (bead `maykr-8nv`).
Branch `b-ident`, begun on `bae6e7d`. This file stands in for the entry in `PLAN.md`, which was not
edited. The names here are made up.

`commits_as`, as it is called here, became `acts_as` before it was released: name and login, and on in the
shipped `uac.toml`. See `land.md`.

## What was built

A Project says in its `forge.toml` who the commits of its Sessions are by:

```toml
remote = "https://forge.example/acme/widget.git"
repository = "forge.example/acme/widget"

[author]
name = "widget-factory[bot]"
email = "7+widget-factory[bot]@example.invalid"
```

| Session | `[author]` is there | it is not |
| --- | --- | --- |
| of a seat | that name and address, as author and committer, whatever the host's git has | git refuses the commit, whatever the host's git has |
| of the coordinating role, with `commits_as = "slayer"` in its role file | the name the host's git has; without one git refuses | the same |
| an onboarding session | the Slayer's `git`, untouched, as before | the same |

- `maykrd check` has a note for a Project without `[author]`, with what to write.
- The `forge.toml` that `maykr onboard` writes has the table as a comment.
- A name or address git would change without a word (empty, `<`, `>`, a control character, a blank or
  a punctuation mark at an end) is refused when the file is read. Not every git leaves out the same:
  2.54 keeps a full stop at an end. It is refused all the same, as the Arenas' gits may differ.
- The daemon reads the files when it opens a Project: a Session that runs keeps what it was given.

## Decided

- **`[author]`, with `name` and `email`**: the table `daemon.toml` has for the daemon's own merge
  commits, and the same type. The two are not the same setting. A landing stays by the daemon's.
- **The environment, by `maykr_shims::session_env`**, beside the credential helper: `GIT_AUTHOR_*` and
  `GIT_COMMITTER_*`. They win over every configuration of the host and over `git -c user.name=…`.
- **The refusal is an empty name in those variables.** `user.useConfigOnly` alone does not do it: it
  stops git from making a name out of the account and the host, but not from taking the one in the
  host's configuration, and that is the Slayer's. git refuses an empty name itself (`fatal: empty ident
  name (for <>) not allowed`). Its words for a missing one tell the reader to run `git config
  --global`, which an agent would do, in the Slayer's home.
- **`user.useConfigOnly` is set in every Session all the same**, as the fourth entry of
  `GIT_CONFIG_COUNT`. It is what refuses for a role that commits as the Slayer on a host without a name.
- **A commit by the Project's name is not signed** (`commit.gpgSign=false`, the fifth entry; found in
  the review). On a host whose git signs every commit, gpg looks for a key of the committer: there is
  none for the Project's name, and every commit failed. With `user.signingkey` set it would be signed
  with the Slayer's key. A role with `commits_as = "slayer"` signs as its host does. `git commit -S`
  still asks for a signature.
- **How the coordinating role is told apart.** `RuleSet::coordinator()` names the role. Nothing in the
  code says that one of its Sessions works with the Slayer's own account: it gets the same credential
  helper as every seat. So its role file says it, `commits_as = "slayer"`, off in the shipped file. On
  any other role the line is refused when the file is read: only the UAC acts with that account.
- **A note in the check, not a wrong.** A Project that only plans needs no author, and a home that was
  right yesterday does not become wrong.

## Looked at in `../vega`

vega 1.0 has nothing for this. It sets these variables in the tests of `vega-bd-sync`, `onboard` and
`gate` only; its Sentinels committed with whatever the host had. Nothing was reused.

## Tests

- `maykr-shims`, `a_commit_of_a_session_is_by_whom_it_was_given_and_else_by_nobody`: the real git, on a
  host with no name and on one with another in `user`, `author` and `committer`.
- `maykr-shims`, `a_commit_in_the_name_of_the_project_is_not_signed_by_the_person_of_the_host`.
- `maykrd`, `far.rs`, `a_session_commits_as_its_project_says_and_never_as_the_person_of_the_host`: from
  the files of a Project through a started Session to the commit, on both Arenas.
- `maykrd`, `check.rs`; `maykr-daemon`, `evidence.rs` and `roles.rs`: the note, the files, the refusals.
- The stand-in Sentinel of the rehearsal gives git no name any more. The stage's `forge.toml` does.

## Open

- Should the sessions' commits be signed one day, they need a key of their own. The daemon's own git
  signs nothing either.
- **Before a daemon with this starts anywhere, every Project there needs its `[author]`.** Until then no
  Session of it can commit. The name and address the bead gives belong in the real `forge.toml`.
- `commits_as` is about the name only. The manifest gives the UAC the Slayer's forge account, and no
  code does: its `git` gets the App's token like every seat's. With the line, a commit in the Slayer's
  name would be pushed by the App.
- The refusal says what is wrong and not what to do. The `git` shim could add a hint.
- The daemon does not ask for the author in `maykr onboard`.
- In a Session, a test suite of a repository that makes commits under a name of its own by `git config`
  or `-c` gets the Session's name, or the refusal. It has to set the variables, or to empty its
  environment, as the tests here do.
