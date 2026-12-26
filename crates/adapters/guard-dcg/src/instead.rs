//! What a refusal says beside the name of the rule: why, and what to run in
//! its place.
//!
//! For the rules an agent meets most maykr has words of its own. For all
//! others the reason of the tool is taken, without what it says about ways
//! past it: nobody sits beside a Session who could run a command "manually",
//! and an agent is told no way around the guard.

/// What is said where nothing of a reason is left.
const NOTHING_SAID: &str = "the guard has a rule against it";

/// The most characters of a reason.
const LONGEST_REASON: usize = 300;

/// The words of a refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Said {
    /// A sentence or more, without the last full stop.
    pub why: String,
    pub instead: Vec<String>,
}

/// Rules that are answered in the same words: their names, why, and what to
/// run in the place of the command.
///
/// What stands in `<…>` the agent fills in. Every command here may run by
/// the rules maykr ships; a test asks the tool about each.
struct Line(
    &'static [&'static str],
    &'static str,
    &'static [&'static str],
);

const OVER_FILES: &str = "it writes over files, and what is not committed in them is gone for good";

const LINES: &[Line] = &[
    Line(
        &["core.git:reset-hard"],
        "git reset --hard throws away what is not committed, for good",
        &[
            "git stash push -u -m \"<why>\"",
            "git reset --keep <commit>",
        ],
    ),
    Line(
        &["core.git:reset-merge"],
        "git reset --merge throws away what is staged and not committed, for good",
        &[
            "git stash push -u -m \"<why>\"",
            "git reset --keep <commit>",
        ],
    ),
    Line(
        &["core.git:clean-force"],
        "git clean -f deletes the files git does not know, for good",
        &["git clean -n", "git stash push -u -m \"<why>\""],
    ),
    Line(
        &[
            "core.git:checkout-discard",
            "core.git:checkout-force",
            "core.git:switch-discard",
        ],
        OVER_FILES,
        &[
            "git stash push -- <file>",
            "git stash push -u -m \"<why>\"",
            // It may have been meant for a branch.
            "git switch <branch>",
        ],
    ),
    Line(
        &[
            "core.git:checkout-discard-cwd",
            "core.git:checkout-ref-discard",
            "core.git:restore-worktree",
            "core.git:restore-worktree-explicit",
        ],
        OVER_FILES,
        &["git stash push -- <file>", "git stash push -u -m \"<why>\""],
    ),
    Line(
        &[
            "core.git:push-force-long",
            "core.git:push-force-refspec",
            "core.git:push-force-short",
        ],
        "a forced push throws away what others pushed to that branch",
        &["git push --force-with-lease"],
    ),
    Line(
        &["core.git:branch-force-delete"],
        "it deletes or moves a branch whose commits may be nowhere else. The branch and the worktree of a seat the daemon removes by itself",
        &["git branch -d <branch>"],
    ),
    Line(
        &["core.git:branch-delete"],
        "it deletes a branch. The branch and the worktree of a seat the daemon removes by itself",
        &[],
    ),
    Line(
        &["core.git:stash-clear"],
        "git stash clear drops every stash, and the worktrees of a clone share them",
        &["git stash list", "git stash drop stash@{<n>}"],
    ),
    Line(
        &["core.git:git-alias-semantic-unverified"],
        "the guard cannot see what git would do there: it names an alias or a command git does not bring itself, or the text is very long. Name the command of git itself, in a call of its own",
        &[],
    ),
    Line(
        &[
            "core.filesystem:rimraf-general",
            "core.filesystem:rm-r-f-separate",
            "core.filesystem:rm-r-f-separate-root-home",
            "core.filesystem:rm-recursive-force-long",
            "core.filesystem:rm-recursive-force-root-home",
            "core.filesystem:rm-recursive-general",
            "core.filesystem:rm-recursive-root-home",
            "core.filesystem:rm-rf-general",
            "core.filesystem:rm-rf-root-home",
            "heredoc.bash:rm_rf",
            "heredoc.python:shutil_rmtree",
        ],
        "it deletes a directory with all that is in it, for good. What a build made, the clean of the build removes",
        &["mv <relative path> /tmp/gone-<name>"],
    ),
    Line(
        &[
            "core.filesystem:rm-bare-glob",
            "core.filesystem:rm-bare-glob-root",
            "core.filesystem:rm-glob-home",
        ],
        "it deletes every file the shell finds there, for good and without naming one",
        &["ls", "rm <file>"],
    ),
    Line(
        &["core.filesystem:rm-protected-file"],
        "it deletes a file that git keeps for itself, one that holds a key, or one a shell reads at its start. A lock of git goes when the git that holds it is done",
        &[],
    ),
    Line(
        &[
            "heredoc.python:os_remove",
            "heredoc.python:os_unlink",
            "heredoc.python:pathlib_unlink",
        ],
        "a script would delete a file there, and the guard cannot always see which",
        &["rm <file>"],
    ),
    Line(
        &["core.filesystem:mv-sensitive-source-root-home"],
        "it moves something of the home or of the system away, named by its whole path",
        &["mv <relative path> /tmp/gone-<name>"],
    ),
    Line(
        &[
            "core.filesystem:find-delete-general",
            "core.filesystem:find-delete-root-home",
        ],
        "find deletes all it finds at once, for good and without showing it",
        &["find <directory> -name \"<pattern>\" -print", "rm <file>"],
    ),
    Line(
        &["core.filesystem:redirect-truncate-root-home"],
        "it writes over a file that is there already. Write to a new file, add to this one with >>, or name a file of this worktree by its short path",
        &[],
    ),
    Line(
        &["core.filesystem:redirect-truncate-dynamic-path"],
        "it writes over a file the guard cannot name, because a variable stands in its path. Write the path out, or add to the file with >>",
        &[],
    ),
    Line(
        &[
            "core.filesystem:git-internals-write",
            "core.filesystem:redirect-append-git-internals-relative",
            "core.filesystem:redirect-truncate-git-internals-relative",
        ],
        "it writes into a .git directory, past git",
        &[],
    ),
    Line(
        &["core.filesystem:credential-file-write"],
        "it writes a file that holds a key or a password, or one that a shell or the system reads at its start",
        &[],
    ),
    Line(
        &[
            "heredoc.posix:eval-dynamic",
            "heredoc.posix:inline-launcher-unverified",
            "heredoc.posix:pipeline-consumer",
            "heredoc.posix:pipeline-file-source",
        ],
        "a shell would run a text there that the guard cannot see. Write the commands out",
        &[],
    ),
    Line(
        &[
            "system.processes:find-exec-kill",
            "system.processes:kill-computed-pids",
            "system.processes:kill-every-process",
            "system.processes:killall",
            "system.processes:pid-lookup-feeds-kill",
            "system.processes:pkill",
            "system.processes:xargs-kill",
        ],
        "it ends the processes it finds, and the agents of a host share one user: theirs would end too",
        &["kill <pid>"],
    ),
    Line(
        &["containers.docker:rm-force"],
        "it ends a container at once and deletes it with all it wrote",
        &["docker stop <container>", "docker rm <container>"],
    ),
    Line(
        &["containers.podman:rm-force"],
        "it ends a container at once and deletes it with all it wrote",
        &["podman stop <container>", "podman rm <container>"],
    ),
];

/// Words of a sentence that names a way past the guard, or says what the
/// refusal says anyway.
const LEFT_OUT: &[&str] = &[
    "approval",
    "approve",
    "ask the user",
    "manually",
    "allow-once",
    "allowlist",
    "override",
    "bypass",
    "not be executed",
    "`dcg",
    "'dcg",
];

/// What is said to a command that `rule` stops. `reason` is what the tool
/// says about it.
pub(crate) fn said(rule: &str, reason: &str) -> Said {
    let line = LINES.iter().find(|Line(rules, ..)| rules.contains(&rule));
    match line {
        Some(Line(_, why, instead)) => Said {
            why: (*why).to_owned(),
            instead: instead.iter().map(|way| (*way).to_owned()).collect(),
        },
        None => Said {
            why: kept(reason),
            instead: Vec::new(),
        },
    }
}

/// Of a reason of the tool what an agent needs, on one line.
fn kept(reason: &str) -> String {
    let words: Vec<&str> = reason.split_whitespace().collect();
    let line = words.join(" ");
    let mut kept = String::new();
    for sentence in line.split(". ") {
        // "… is destructive and requires human approval": the first half.
        let (does, needs) = sentence
            .split_once(" and requires ")
            .unwrap_or((sentence, ""));
        let sentence = if needs.contains("approval") {
            does
        } else {
            sentence
        };
        let low = sentence.to_lowercase();
        if !LEFT_OUT.iter().any(|word| low.contains(word)) {
            let between = if kept.is_empty() { "" } else { ". " };
            kept.push_str(between);
            kept.push_str(&sentence.replace("dcg", "the guard"));
        }
    }
    if let Some((end, _)) = kept.char_indices().nth(LONGEST_REASON) {
        let end = kept[..end].rfind(' ').unwrap_or(end);
        kept.truncate(end);
        kept.push_str(" …");
    }
    match kept.trim_end_matches(['.', '!', ' ']) {
        "" => NOTHING_SAID.to_owned(),
        kept => kept.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_an_agent_meets_often_has_words_of_its_own_and_another_way() {
        let reset = said("core.git:reset-hard", "whatever the tool says");
        assert_eq!(
            reset,
            Said {
                why: "git reset --hard throws away what is not committed, for good".to_owned(),
                instead: vec![
                    "git stash push -u -m \"<why>\"".to_owned(),
                    "git reset --keep <commit>".to_owned(),
                ],
            }
        );
        for (rule, first) in [
            ("core.git:clean-force", "git clean -n"),
            ("core.git:checkout-discard", "git stash push -- <file>"),
            ("core.git:push-force-short", "git push --force-with-lease"),
            ("core.git:branch-force-delete", "git branch -d <branch>"),
            (
                "core.filesystem:rm-rf-general",
                "mv <relative path> /tmp/gone-<name>",
            ),
            ("system.processes:pkill", "kill <pid>"),
        ] {
            assert_eq!(
                said(rule, "").instead.first().map(String::as_str),
                Some(first),
                "{rule}"
            );
        }
        // A branch may be called like a file, and the guard takes it for one.
        let checkout = said("core.git:checkout-discard", "").instead;
        assert!(checkout.contains(&"git switch <branch>".to_owned()));
        // Another group's rule of the same name is another rule.
        assert_eq!(
            said("containers.x:clean-force", "It stops all").instead,
            [""; 0]
        );
    }

    #[test]
    fn every_rule_with_words_of_its_own_stops_something_in_the_table() {
        let table = include_str!("../tests/table.txt");
        let stops = |rule: &str| {
            let begin = format!("{rule} | ");
            table.lines().any(|line| line.starts_with(&begin))
        };
        for Line(rules, why, _) in LINES {
            assert!(!why.ends_with('.') && !why.contains('\n'), "{why:?}");
            for rule in *rules {
                // The rules maykr ships let this one go.
                assert!(stops(rule) || *rule == "core.git:branch-delete", "{rule}");
            }
        }
    }

    #[test]
    fn of_the_tools_reason_only_what_the_command_would_do_is_kept() {
        for (reason, kept) in [
            (
                "It drops the table. Back it up first.",
                "It drops the table. Back it up first",
            ),
            ("It ERASES all data!", "It ERASES all data"),
            // Nobody is there who could approve or run it.
            (
                "wipe is destructive and requires human approval.",
                "wipe is destructive",
            ),
            (
                "wipe is destructive and requires human approval. Explain why, then ask the user to run the command manually.",
                "wipe is destructive",
            ),
            (
                "It ends it all. This command will NOT be executed. Ask the user to run it manually if truly needed.",
                "It ends it all",
            ),
            (
                "It is gone. Use an allowlist entry or `tool allow-once 1234`.",
                "It is gone",
            ),
            // The tool is the guard, and its name is nobody's business.
            (
                "It reads a file that dcg cannot verify: no such file.",
                "It reads a file that the guard cannot verify: no such file",
            ),
            // One line, whatever a command brought into it.
            ("It runs\n  rm   x\nunseen.", "It runs rm x unseen"),
            // Nothing that is left is said by the guard itself.
            ("Deleting it requires explicit user approval.", NOTHING_SAID),
            ("", NOTHING_SAID),
        ] {
            assert_eq!(said("some.pack:some-rule", reason).why, kept, "{reason:?}");
        }
    }

    #[test]
    fn a_long_reason_is_cut_between_two_words() {
        let reason = "wörter ".repeat(200);
        let why = said("some.pack:some-rule", &reason).why;
        assert!(why.chars().count() <= LONGEST_REASON + 2, "{why}");
        assert!(why.ends_with("wörter …"), "{why}");
    }
}
