# Port: secrets

The keys of the tools a session calls, given to one command and never to a session.
Ported from `vega secrets` of 1.0. Built 2026-12-24 on the branch `p-secrets`.

## Know this first

- **It works on the daemon's host only.** Under `trust = "none"` the daemon answers the socket
  in its home and nothing else (PLAN 12e). So `maykr secret run` gets nothing in an Arena on
  another host, and nothing on the Slayer's own machine. Until the daemon listens, 1.0 serves
  the other hosts.
- **The way in for a value.** The password manager is on the Slayer's machine, and the daemon's
  host has no screen. So a value is set with:

  ```sh
  <password manager> | ssh <the daemon's host> maykr secret set <name>
  ```

- **The daemon stands before every tool with a key.** A call waits behind the job the daemon has
  in hand. While the work stores move to another version of their tool, every call is refused:
  ask again in a minute. While the daemon is down nothing with a key starts. In 1.0 a key needed
  no daemon.
- **The backups hold neither the values nor their key.** `<state>/secrets` is not in them. The
  Slayer keeps every value in the password manager and sets it again after a loss.
- **A whole shell gets no keys.** About 99 % of the use of 1.0 is a helper that gives the shell
  of one checkout its keys. It is not ported. Until it is, such a Project wraps each command in
  `maykr secret run`. 1.0 turned that down as a rewrite per project. It is the price here.

## How it is used

The Slayer declares each secret in `<config>/secrets.toml`. No value stands there.

```toml
[secrets.catalog]
env = "CATALOG_API_KEY"   # the variable a command gets it in
for = ["catalog"]         # the words a command may ask with
arenas = ["main"]         # whose sessions get it; without it the Slayer alone
```

```sh
maykr secret list                                   # who gets what, never a value
<password manager> | maykr secret set catalog       # the Slayer, from a pipe only
maykr secret run --for catalog -- catalog sync      # one command gets the variables
maykrd check                                        # what has no value yet
```

`maykr` becomes the command. So input, output, exit code and process are the command's own.

## What was done

- **Facade `Secrets`** in the core: `list`, `give`, `set`. The rule who gets what stands there
  once (`secrets_for`). The fake and the real store use it, and one contract holds both.
- **`FileSecrets`** in `maykr-daemon` (`secrets_file.rs`), beside the token store. The key is 32
  random bytes, mode 0600, made at the first `set`. Each value is a file of its own, sealed with
  ChaCha20-Poly1305 and bound to its name. No new dependency: `ring` was there.
- **Three verbs.** `secret_list` and `secret_env` are for every known caller. `secret_set` is the
  Slayer's. The Arena is the one of the role in the Project's configuration. A request has no
  field for it. The new error code is `no_secret`.
- **Three commands.** `maykr secret list`, `run` and `set`.
- **`maykrd`** says one line at its start when no secret is declared. `maykrd check` names a
  secret without a value and an Arena that is not declared.

## Reused from 1.0

- The shape: `run --for <word> -- <command>`, a file that names the secrets without values, and
  `for` as order, not as a wall. The `exec` of the command and the cut of the line ends.
- Not the age format, the recipients, `rekey`, `host` and `adopt`: there is one copy, on one host.
- Not its rule for what cannot be opened. See number 7 below.
- No code was copied. maykr had the writer for private files and the sealing library.

## What it guards, and what it does not

- The sealing keeps `cat` and `grep` from putting a value into a transcript. That is all. The key
  lies beside the values, so whoever runs as the daemon's user can open them. The same user can
  also read the environment of a command while it runs.
- Under `trust = "none"` a call without a token is the Slayer. A session that drops its token gets
  every secret and can set one. `arenas` is order there, no wall.
- In a session `env` and `printenv` are refused as the command. It is a nudge, and the help says
  so. `sh -c env` passes. Any command can print what it is given.
- No answer but the one to `secret_env` holds a value: no bead, no log of the daemon, no error, no
  debug form, no output of the CLI, with `--json` neither.
- A refusal of `secrets.toml` names the line or the entry and never repeats the text. A value that
  was pasted there is not shown.
- Two holes are left. A value that is itself a valid name (small letters, digits, dashes) and is
  pasted as a name, into `for` or into `arenas` is taken for one, and the list shows it. A value
  that starts with a dash and stands on the command line of `secret set` is taken for a flag, and
  the refusal names it.

## Decided

- The word after `--for` is a `Purpose`. `ToolName` names a tool the daemon installs.
- The store is a module of `maykr-daemon` and no crate of its own, as the token store is.
- A `secrets.toml` that is refused stops the start of the daemon, as `arenas.toml` does. At a
  `set` it is refused too, and what counted before counts on.
- Nothing is written down of who got what. The log of 1.0 had no bound and no reader.
- A value on the wire has a type of its own that hides it. The type of the session token got no
  JSON form.
- `secret_env` brings no hints of the daemon: they would stand in the output of the command.
- `maykr secret run` prints a refusal on stderr, for stdout is the command's. It ends with 1 or 2
  as every command does, with 127 where the command is not found, with 126 where it cannot be
  started.
- The command stands behind `--`. Without it maykr would read the command's flags as its own.
- `env X=1 tool` is refused in a session too: the name counts. Write `X=1 maykr secret run ...`.
- The line ends at the end of a value go, as in `$(...)` and in 1.0. An empty value, one that is
  no text and one with a NUL are refused.
- A value on the command line is refused, and the refusal does not repeat it, but for the hole
  above.
- A variable is capital letters, digits and underscores, no digit first, not `MAYKR_` at the start.
  No list of further names is refused.
- Two secrets for the same word that name the same variable are refused, also when they are for
  different Arenas: the Slayer would get both.
- When the key is lost, no new one is made while values lie there. The daemon says what to do.
- The list shows every known caller every secret, with the state it has for that caller: `ok`,
  `no_value`, `unreadable`, `not_for_arena`.
- Left out on purpose: secrets for the gate, for it runs code an agent wrote.

## Decided (please confirm)

1. Values lie sealed on the daemon's host only, the key beside them, without a backup. Not chosen:
   the format of 1.0, which brings at least 20 dependencies and is for many copies.
2. There are two scopes, `for` and `arenas`. Role, Project and hold are not looked at. An entry
   without `arenas` is for the Slayer alone. A call without a token is the Slayer and gets any.
3. `secrets.toml` is read at the start and at every `maykr secret set`, and at no other time. So a
   secret that is taken from an Arena is given there until then. The list says what counts.
4. A value comes from a pipe only. There is no prompt: it would be a new dependency.
5. The key of the forge App stays a file of its own.
6. The manifest gets a row "Secrets". Its text is below.
7. **Refuse, and start nothing**, when a secret that is due has no value or cannot be read, and
   when none for that word is for this Arena. Only what is for other Arenas is left out, and one
   line on stderr names it. 1.0 named what it could not open, left it out and started the
   command. There a host often could not open the secret of another host. Here there is one copy,
   and a command that runs without one of its keys leaves something out and says nothing.

## Open

- **Before the daemon listens:** the wire is not encrypted. A forge token lives an hour and writes
  one repository. A key of a tool lives until somebody rotates it. Whether it may travel so must
  be decided first.
- The helper for the shell of a checkout. `maykr secret run --for <name> -- direnv dump` is an
  ordinary command here, so the helper can stand on it as in 1.0.
- Nothing takes a value away. An entry that is taken out of the file is given to nobody after the
  next `set` or a restart, but its sealed file stays until a person removes it.
- A record of use, should the Slayer want one: the newest lines, up to a fixed number.
- Scopes per role or Project wait for the Keycard. An entry can take a further key for them later.
- A date a value ends at, and an import from 1.0. There is neither.
- The shipped role prompts do not name `maykr secret`. A session finds it in `maykr --help`.
- `maykrd check` does not look at the mode of the key file. The daemon refuses a key that others
  can read when it needs it.

## What needs the real world

- The Slayer sets one real value from the password manager, over `ssh`. A shell without a login
  may not find `maykr` on its path: then the command names the whole path.
- A real session runs a real tool with it. Its transcript is searched for the value. This waits
  for PLAN step 11.
- A second Arena on another host. This waits for a daemon that listens, which `trust = "none"`
  refuses.

## At the merge

Every port adds lines to the same lists. Most clashes are a line or two added at the same place,
and both sides stay. It needs a step of its own, as 10h and 10l were.

- `maykr-core`, `maykr-daemon`, `maykr-testkit`: `lib.rs`; in the core `ParseError` too.
- `maykr-api`: `Verb` with `NAMES`, `name()`, `writes()` and `who()`, `Reply`, the error codes,
  the field, the dispatch and `in_project` in `api.rs`, `api/hints.rs`. Tests: `every_verb` in
  `tests/api/main.rs`, the lists in `identity.rs` and `hints.rs`.
- `maykr-cli`: `COMMANDS`, `again.rs`, `render.rs`. Tests: `World` and `busy().lines()` in
  `tests/cli/main.rs`, `commands.rs`, `tests/binary.rs`.
- `maykr-client`: `Env`.
- `maykrd`: `compose.rs`, `check.rs`, `tests/check.rs`.

Three things work another way now, and a port that touches them must know it:

- `args.rs`: an argument whose name ends with `...` is a command line of its own behind `--`.
- `main.rs` runs every command line through `secret::run`, which calls `maykr_cli::run`.
- In the tests of the CLI `ok` and `fails` put `--json` in front of the command. Behind `--` it
  would belong to the command that `secret run` starts.

To do in that step:

- Add a scene to the rehearsal: a session runs a command with a secret. Add its value to
  `no_secret_in_any_output` in `maykrd/tests/stage/mod.rs`.
- Write the step into PLAN.md, and say there that `<state>/secrets` is not in the backups.
- Add a row to the table of blocks in MANIFEST.md, with these cells:
  - Block: **Secrets**
  - Definition: The keys of the tools sessions call, given to one command and never to a session.
    The Slayer declares each: its variable, what it is for, the Arenas whose sessions get it.
  - Contract: list, give (to one command, all that are due or none), set
  - First adapter: sealed files on the daemon's host
