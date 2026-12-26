//! The rules of the guard, turned into the file the tool reads.
//!
//! The tool takes a name it does not know in silence. Whether the names in
//! the rules are its own is asked elsewhere (`unknown`).

use std::path::{Component, Path};

use maykr_core::GuardRules;
use maykr_core::guard::Stance;
use toml::{Table, Value};

/// The rules maykr ships: the text of a `guard.toml`.
pub const SHIPPED: &str = include_str!("../guard.toml");

/// The name of the rules file in the directory the guard is given.
pub const RULES_FILE: &str = "rules.toml";

/// How long the tool thinks about one command before it says that it could
/// not judge it, in milliseconds.
const THINKS: i64 = 3000;

/// The longest command the tool reads, in bytes. A script that is handed
/// to a shell in one piece fits.
pub(crate) const LONGEST: usize = 2 << 20;

/// The rules about deleting a directory with all that is in it, wherever it
/// lies. The one about `--recursive --force`, both written out, knows no
/// exception.
const DELETES: &[&str] = &["rm-rf-general", "rm-r-f-separate", "rm-recursive-general"];

/// The same, right below the home, in a dot directory there, and in a
/// directory of the system.
const DELETES_NEAR_HOME: &[&str] = &[
    "rm-rf-root-home",
    "rm-r-f-separate-root-home",
    "rm-recursive-force-root-home",
    "rm-recursive-root-home",
];

/// The rule about a file that is there and is written over with `>`, by its
/// whole path. By a short one the tool lets it go.
const WRITES_OVER: &[&str] = &["redirect-truncate-root-home"];

/// The rules maykr ships. They count where no file says anything.
pub fn shipped() -> GuardRules {
    GuardRules::parse(SHIPPED).expect("the rules maykr ships are valid; a test reads them")
}

/// The file the tool reads for one Session, or what is wrong with the rules.
/// `worktree` is the directory the Session works in. Do not name the home
/// itself or a directory above it: the files of the user would then count as
/// the work of the Session, and may be written over by their whole path.
///
/// A clean directory becomes an exception by its path, for the rules about
/// deleting alone. The tool holds it against the literal paths of a command:
/// a second path outside, a `..`, a variable or a pattern in it, and a second
/// command behind it are refused as before.
pub fn rules_file(rules: &GuardRules, worktree: Option<&Path>) -> Result<String, String> {
    if let Some(name) = rules.clean.iter().find(|name| !is_plain(name)) {
        return Err(format!(
            "clean takes the plain names of directories, and {name:?} is none"
        ));
    }
    let below = |root: &str| -> Vec<String> {
        let names = rules.clean.iter();
        names.map(|name| format!("{root}**/{name}")).collect()
    };
    let mut exceptions = vec![(DELETES, below(""))];
    if let Some(worktree) = worktree.and_then(as_pattern) {
        exceptions.push((DELETES_NEAR_HOME, below(&worktree)));
        exceptions.push((WRITES_OVER, vec![format!("{worktree}**")]));
    }
    let mut open = Table::new();
    for (names, targets) in exceptions {
        for name in names.iter().filter(|_| !targets.is_empty()) {
            let targets =
                Table::from_iter([("exempt_target_globs".to_owned(), targets.clone().into())]);
            open.insert(format!("core.filesystem:{name}"), targets.into());
        }
    }

    let stances = rules.rules.iter().map(|(rule, stance)| {
        let word = match stance {
            Stance::Let => "log",
            Stance::Stop => "deny",
        };
        (rule.clone(), Value::from(word))
    });
    let packs: Vec<Value> = rules
        .packs
        .iter()
        .map(|pack| pack.as_str().into())
        .collect();
    let table = |entries: Vec<(&str, Value)>| -> Value {
        let entries = entries.into_iter();
        Table::from_iter(entries.map(|(key, value)| (key.to_owned(), value))).into()
    };
    let longest = i64::try_from(LONGEST).expect("a small number");
    let file = table(vec![
        (
            "general",
            table(vec![
                ("hook_timeout_ms", THINKS.into()),
                ("max_command_bytes", longest.into()),
                // It asks nobody for a newer version and mends no hook.
                ("check_updates", false.into()),
                ("self_heal_hook", false.into()),
            ]),
        ),
        ("packs", table(vec![("enabled", packs.into())])),
        (
            "policy",
            table(vec![("rules", Table::from_iter(stances).into())]),
        ),
        ("rules", open.into()),
    ]);
    toml::to_string(&file).map_err(|error| format!("the rules cannot be written: {error}"))
}

/// Whether a text names one directory and nothing more: no path, no pattern
/// and nothing a shell or a program reads as something else.
fn is_plain(name: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || "._-".contains(c);
    name.chars().all(plain) && !name.starts_with('-') && !["", ".", ".."].contains(&name)
}

/// A directory with a slash behind it, as the beginning of a pattern. `None`
/// for one that a pattern would read as more than this one directory: then
/// it opens nothing.
fn as_pattern(dir: &Path) -> Option<String> {
    let mut parts = dir.components();
    let from_root = parts.next() == Some(Component::RootDir);
    let mut pattern = String::from("/");
    for part in parts {
        let Component::Normal(name) = part else {
            return None;
        };
        let name = name.to_str()?;
        if name.contains(['*', '?', '[', ']', '{', '}', '!', '\\']) {
            return None;
        }
        pattern.push_str(name);
        pattern.push('/');
    }
    (from_root && pattern != "/").then_some(pattern)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use maykr_core::guard::Stance;
    use toml::{Table, Value};

    use super::*;

    fn written(rules: &GuardRules, worktree: Option<&str>) -> Table {
        let text = rules_file(rules, worktree.map(Path::new)).expect("valid rules");
        toml::from_str(&text).expect("the file is TOML")
    }

    fn at<'a>(table: &'a Table, path: &[&str]) -> Option<&'a Value> {
        let mut found = table.get(path[0])?;
        for key in &path[1..] {
            found = found.get(key)?;
        }
        Some(found)
    }

    fn texts(value: Option<&Value>) -> Vec<&str> {
        let list = value.and_then(Value::as_array);
        let list = list.unwrap_or_else(|| panic!("{value:?} is no list"));
        list.iter().filter_map(Value::as_str).collect()
    }

    fn clean(names: &[&str]) -> GuardRules {
        GuardRules {
            clean: names.iter().map(|name| (*name).to_owned()).collect(),
            ..GuardRules::default()
        }
    }

    /// The targets a rule about deleting does not stop.
    fn open<'a>(file: &'a Table, rule: &str) -> Vec<&'a str> {
        let rule = format!("core.filesystem:{rule}");
        texts(at(file, &["rules", &rule, "exempt_target_globs"]))
    }

    #[test]
    fn the_shipped_rules_are_what_the_text_says() {
        let rules = shipped();
        let packs = [
            "containers.docker",
            "containers.podman",
            "database.postgresql",
            "secrets.onepassword",
            "system.processes",
        ];
        assert!(rules.packs.iter().eq(packs), "{:?}", rules.packs);
        assert!(rules.clean.contains("target") && rules.clean.contains("node_modules"));
        // In some repositories these hold sources.
        assert!(!rules.clean.contains("build") && !rules.clean.contains("out"));
        assert_eq!(
            rules.rules.into_iter().collect::<Vec<_>>(),
            [("core.git:branch-delete".to_owned(), Stance::Let)]
        );
        // What maykr ships passes its own look at the names.
        rules_file(&shipped(), Some(Path::new("/work/p1"))).expect("the shipped rules are written");
    }

    #[test]
    fn packs_and_stances_are_what_the_tool_calls_them() {
        let rules = GuardRules {
            packs: BTreeSet::from(["system.processes".to_owned()]),
            rules: [
                ("core.git:branch-delete".to_owned(), Stance::Let),
                ("core.git:stash-drop".to_owned(), Stance::Stop),
            ]
            .into(),
            ..GuardRules::default()
        };
        let file = written(&rules, None);

        assert_eq!(
            texts(at(&file, &["packs", "enabled"])),
            ["system.processes"]
        );
        let stance = |rule| at(&file, &["policy", "rules", rule]).and_then(Value::as_str);
        assert_eq!(stance("core.git:branch-delete"), Some("log"));
        assert_eq!(stance("core.git:stash-drop"), Some("deny"));
        // Nothing is opened by its text.
        assert_eq!(file.get("overrides"), None);
        // It has the time and the length the guard counts on, and does
        // nothing of its own.
        let general = |key| at(&file, &["general", key]).cloned();
        assert_eq!(general("hook_timeout_ms"), Some(Value::Integer(3000)));
        assert_eq!(general("max_command_bytes"), Some(Value::Integer(2 << 20)));
        assert_eq!(general("check_updates"), Some(Value::Boolean(false)));
        assert_eq!(general("self_heal_hook"), Some(Value::Boolean(false)));
    }

    #[test]
    fn a_clean_directory_is_a_target_and_near_the_home_only_in_the_worktree() {
        let file = written(&clean(&["target", ".venv"]), Some("/home/x/.trees/p1"));
        for rule in ["rm-rf-general", "rm-r-f-separate", "rm-recursive-general"] {
            assert_eq!(open(&file, rule), ["**/.venv", "**/target"], "{rule}");
        }
        for rule in [
            "rm-rf-root-home",
            "rm-r-f-separate-root-home",
            "rm-recursive-force-root-home",
            "rm-recursive-root-home",
        ] {
            let inside = ["/home/x/.trees/p1/**/.venv", "/home/x/.trees/p1/**/target"];
            assert_eq!(open(&file, rule), inside, "{rule}");
        }
        // What is written into the worktree by its whole path is no more
        // than what is written there by a short one.
        assert_eq!(
            open(&file, "redirect-truncate-root-home"),
            ["/home/x/.trees/p1/**"]
        );
    }

    #[test]
    fn without_a_worktree_a_name_can_mean_nothing_is_open_near_the_home() {
        // No worktree, a short path, and paths a pattern would read as
        // more than one directory.
        for worktree in [
            None,
            Some("trees/p1"),
            Some("/"),
            Some("/work/p[1]"),
            Some("/work/p*"),
            Some("/work/p?"),
            Some("/work/{a,b}"),
            Some("/work/a\\b"),
            Some("/work/../etc"),
        ] {
            let file = written(&clean(&["target"]), worktree);
            assert_eq!(open(&file, "rm-rf-general"), ["**/target"], "{worktree:?}");
            for rule in ["rm-rf-root-home", "redirect-truncate-root-home"] {
                let rule = format!("core.filesystem:{rule}");
                assert_eq!(at(&file, &["rules", &rule]), None, "{worktree:?}");
            }
        }
        // Without a clean directory nothing may be deleted by its name.
        let file = written(&GuardRules::default(), Some("/work/p1"));
        assert_eq!(at(&file, &["rules", "core.filesystem:rm-rf-general"]), None);
    }

    #[test]
    fn clean_takes_plain_names_only() {
        for name in [
            "",
            ".",
            "..",
            "*",
            "tar*",
            "**",
            "/",
            "/target",
            "a/target",
            "target/",
            "../target",
            "~",
            "$HOME",
            "{a,b}",
            "[a]",
            "a?",
            "-rf",
            "two words",
            "a\nb",
            "a\\b",
            "'a'",
        ] {
            let refused = rules_file(&clean(&["target", name]), None).expect_err(name);
            assert!(refused.contains(&format!("{name:?}")), "{refused}");
        }
        for name in ["target", ".venv", "__pycache__", "dist-1.2", "Büro"] {
            rules_file(&clean(&[name]), None).expect(name);
        }
    }
}
