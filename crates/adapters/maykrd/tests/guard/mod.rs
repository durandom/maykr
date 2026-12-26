//! A stand-in for the guard's tool, and one for the program behind the shims
//! that asks it, for tests that start Sessions or check a home. They know
//! one rule: a command with `git reset --hard` in it is stopped. Neither runs
//! what it is asked about.
//!
//! Every such test needs one: nothing starts where the guard does not answer.

#![allow(dead_code)]

/// The tool: its version, what it judges, and which names it knows. It
/// gives the command back as it is, so it is good for one without quotes and
/// backslashes.
pub const TOOL: &str = r#"#!/bin/sh
case "$*" in
--version) echo 0.18.1; exit ;;
*'packs')
    on='"enabled":true}' off='"enabled":false}'
    printf '{"packs":[{"id":"core.git",%s,{"id":"strict_git",%s' "$on" "$off"
    for group in containers.docker containers.podman database.postgresql \
        secrets.onepassword system.processes; do
        printf ',{"id":"%s",%s' "$group" "$off"
    done
    echo ']}'
    exit ;;
*'pack info core.git --json')
    echo '{"destructive_patterns":[{"name":"reset-hard"},{"name":"branch-delete"}]}'
    exit ;;
*'pack info strict_git --json')
    echo '{"destructive_patterns":[{"name":"rebase"}]}'
    exit ;;
esac
command=$(cat)
printf '{"schema_version":1,"dcg_version":"0.18.1","command":"%s",' "$command"
case $command in
*'git reset --hard'*)
    printf '"decision":"deny","rule_id":"core.git:reset-hard","reason":"It is gone."}\n'
    exit 1 ;;
*) printf '"decision":"allow"}\n' ;;
esac
"#;

/// The program behind the shims, as the guard of a session:
/// `<shim> guard <tool> <directory>`. A plain call of the CLI it lets go by
/// itself. Without the rules of the session it says no to all else, as the
/// real one does. By its own name it is no tool.
pub const SHIM: &str = r#"#!/bin/sh
if [ "$1" != guard ]; then echo 'one of bd, git' >&2; exit 2; fi
no() { echo "maykr: refused: $1." >&2; exit 2; }
question=$(cat)
command=${question#*'"command":"'}
command=${command%%'"'*}
[ "$command" != 'maykr brief' ] || exit 0
[ -f "$3/rules.toml" ] || no 'the guard did not answer: its rules cannot be read'
printf '%s\n' "$command" | "$2" test --stdin >/dev/null 2>&1
case $? in
0) exit 0 ;;
1) no 'it is gone' ;;
*) no 'the guard did not answer: its program cannot be started' ;;
esac
"#;

/// The same program from before there was a guard: it knows no such word.
pub const OLD_SHIM: &str = "#!/bin/sh\necho 'one of bd, git' >&2\nexit 2\n";
