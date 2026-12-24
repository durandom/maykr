# Port: a web browser of its own for every Session

A Session that checks a page drives a browser with `agent-browser`. All Sessions of an Arena run
as one user, and the tool keeps everything below the home of that user. Two Sessions that use one
session name, or none, would drive one browser and read each other's logins.

This serves Projects that check their own pages. It does not serve work on sites a person has to
sign in to (see "Left out"). The text is for PLAN.md, which this branch does not touch.

## Done

- A new crate, `crates/adapters/browser-ab`: one function without IO, `session_env`. From the id
  of a summon it gives the two variables of one Session.
  - `AGENT_BROWSER_NAMESPACE`: a name of its own, sixteen hex digits. It is the digest of the
    whole summon. The same summon has the same name in every build.
  - `AGENT_BROWSER_IDLE_TIMEOUT_MS`: one hour, which is the tool's own default.
- `Seats::place` gives both to every Session, on the daemon's own host and on every other Arena.
  It asks nothing of the Arena and makes nothing there, so no start can fail by it.
- Plain `agent-browser open <address>` is right in a Session. Whatever session names the scripts
  of a Project use, they are the Session's own.

No verb, no command, no facade, no configuration, no chore. No dependency came in from outside.

## How a role gets it

A person puts the tool and a Chrome on the Arena. The rest is configuration that was there:

```toml
# arenas.toml, at the Arena
capabilities = ["build", "browser"]

# tools.toml, for the Arena: the directory with the program comes along
path = ["/opt/agent-browser/bin", "/usr/bin", "/bin"]

# roles/<role>.toml of the Project
needs = ["build", "browser"]
```

The prompt of the role names the command, as prompts name `git`. Put the tool's native program
into that directory. The launcher of its package looks for `node` on the `PATH`.

## What the real tool showed

agent-browser 0.43.0 with its own Chrome on a Mac, in throwaway homes:

- Two Sessions with one session name have two background programs and two browsers. A login that
  was saved with `--restore` comes back to its own Session and to no other.
- A private socket directory would not have done. With that alone, the second Session read the
  login the first had saved. The namespace divides both.
- What lies in the tool's own directory is not seen. `close --all` closes the Session's own
  browsers and no other.
- A browser nobody uses is gone after the time that was set, its Chrome with it. A window does
  not save it. By the tool's source only its default spares a window: a time that is set never
  does, also when it is the same hour.
- The background program has no terminal. It went on when the terminal it was started from was
  gone, and ended by its idle time. So it outlives its Session, for an hour at most.
- The path of a socket has room for 103 bytes. Below a home too deep for it the tool exits
  with 1 and says how long the path would be. It cuts nothing, starts nothing and does not fall
  back to the browsers everybody shares.
- It writes a namespace its own way: small letters, and one dash or underscore for a run of other
  signs. Two summons spelled out became one name. It leaves hex digits as they are.
- One browser with an empty page takes 13 processes and about 330 MB.
- The variable wins over the `idleTimeout` in a Project's `agent-browser.json`. The flag
  `--idle-timeout` wins over both.

## Decided

- The namespace and not a socket directory: see above.
- The tool refuses a path that is too long, not the function. The function has only the summon.
  Its names are all of one length, so only the home of the user can make a path too long. The
  one who hears of it is the agent that opens a page, and no Session is stopped for it. To leave
  the variables out in that case would put the Session where everybody meets.
- The digest is FNV-1a with 64 bits, in four lines of the adapter. The standard library does not
  promise the same number in the next build. The digest of the steering preview is the same one,
  but private to the core, and a browser is no reason to open it. It is no defence against
  someone who looks for a collision.
- The real test runs only when asked, `MAYKR_TEST_AGENT_BROWSER=<absolute path>`. It opens a
  window for some seconds. It is lent the Chrome the tool downloaded for whoever runs it, to
  read, and touches nothing else of theirs.
- Reused from vega 1.0: two facts, no code. `legacy.rs` knows that a namespace divides the
  tool's directory, and `dev.rs` that the tool can end an idle browser itself. Nearly all of the
  11,000 lines there answer one question: whose browser is this? Here the launch knows it before
  there is a browser.

## Decided (please confirm)

1. No facade, no fake and no contract for this block. A function without IO has nothing to fake,
   and the core never speaks of a browser. This departs from principle 7. The shims are the
   precedent. The facade comes with the first verb that does IO. If the rule is to hold to the
   letter, the facade has one verb, `place`.
2. One browser per Session, no shared window as in 1.0. Two seats of a Project share no login.
   The name hangs on the summon, so the next Session of the same seat starts without the login
   the last one saved.
3. Nothing closes a browser when its Session ends. It stays for up to an hour after its last
   command, with its 330 MB.
4. The hour counts for a window too. A person who works by hand in a window that a Session
   opened loses it an hour after the last command of that Session.
5. The word. "Browser" means a web browser in the name of the crate and as a capability of an
   Arena. PLAN.md, 12a, and the text of `maykr-hud` call the HUD "the browser". Nothing a person
   reads in maykr says both yet. The first command or guide has to choose.

## Left out

- The facade `Browsers`, the verbs, the four `maykr browser` commands, the code `no_browser`, the
  chore, `browsers.toml`, a case in `maykrd check`, the row in the manifest, the guide.
- Closing a browser, and a view of the browsers. They come when browsers that outlive their
  Session turn out to be in the way. Then at the end of a Session, where its token and its
  directory go, and not as a chore. Then the tool is one the daemon drives, and must be checked.
- Signed-in browsers. The infrastructure Project is named as a condition for the end of 1.0. Of
  the browsers of 1.0 it uses the shared signed-in one alone, so this port does nothing for it.
  Before such a browser comes:
  - an Arena with a desktop;
  - a daemon that a Session on another host can reach, which waits for the trust model;
  - the Slayer's word on who may use such a login;
  - a look at the tool's own `--pin-tab`, before the relay of 1.0 is taken over;
  - words other than "browser" and "profile": both mean something else here already.

## Open

- What a Session saved with `--restore` stays in the home of the Arena's user, cookies in plain
  text, below `namespaces/<name>/state/`. No later Session comes back to it. The tool removes
  old ones only below the same name, and only when it is told to. Without `--restore` a few
  bytes per session name stay. Clearing both belongs to the later close.
- The Sessions of an Arena still share the tool's own store of logins (`agent-browser auth`),
  its configuration and its Chrome. A login put into that store is everybody's.
- The way out is open: `--namespace`, `--cdp`, `--auto-connect` and `--profile` lead to other
  browsers. This guards against sloppy agents, not against hostile ones.
- Nobody checks the tool. A version that does not know the namespace would say nothing and share.
  Run the real test against the program of an Arena before a role there says it needs it.
- The tool asks the makers of Chrome whether its Chrome is out of date. A third variable,
  `AGENT_BROWSER_NO_VERSION_CHECK=1`, would end that. The cut names two.

## Needs the real world

- Linux: the libraries and the sandbox of Chrome, and Xvfb for a window without a display. The
  real test runs there as it is.
- The hour itself. Seconds were measured, and nobody waited for the hour.
- A real Session: that its harness hands the variables to the commands an agent runs, and lets
  them start a browser.
- The memory of an Arena where several Sessions had a browser within an hour.

## Tested

- `browser-ab/tests/names.rs`: the name is pinned as text, five summons the tool would read as
  one have five names, a summon of over 400 signs counts whole, the time is the hour.
- `maykrd/tests/far.rs`: every Session finds both variables, on every Arena declared, and nothing
  is asked of the other host for it.
- `browser-ab/tests/real.rs`: four cases with the real tool. They are what the list above says.

Breaks made on purpose, one at a time, each seen red and taken back: the variable of the name
misspelled, one name for all, the summon spelled out, the variable of the time misspelled, the
window asked for and not opened, one summon for every launch, the variables only on another host.
The summon spelled out went through the real test at first: the tool repeats the name it was
given, and not the one it uses. The test looks at the directory of the sockets now.
