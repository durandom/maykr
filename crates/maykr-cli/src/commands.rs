//! The commands of the CLI: what each takes and the request it makes.
//!
//! No command has a way to say who is calling. The token of the
//! environment goes with every request, and the daemon decides.

use std::collections::BTreeMap;

use maykr_api::{SecretValue, Verb};
use maykr_core::steering::Action;
use maykr_core::{ChangeSeq, ClaimNumber, InboxKind, Report, WaitingOn};

use crate::args::{Command, Flag, For, Parsed};
use crate::{agreed, board, history, onboarding, opening};

/// How many beads a list gives when no limit is named.
pub const DEFAULT_LIMIT: u32 = 100;

/// The fields a list can show beyond the ones it always shows.
pub const MORE_FIELDS: &[&str] = &["parent", "labels", "dependencies", "assigned", "owner"];

/// The fields `list` can show: what steering makes of each bead, too. It
/// is asked for with the list, and it is four columns.
pub const LIST_FIELDS: &[&str] = &[
    "parent",
    "labels",
    "dependencies",
    "assigned",
    "owner",
    STEERING,
    WORK,
];

/// The field that says what steering makes of a bead.
pub const STEERING: &str = "steering";

/// The field that says what stands in the way of a bead, in one word.
pub const WORK: &str = "work";

/// The columns `steering` stands for.
pub const STEERING_COLUMNS: &[&str] = &["would_run", "go", "hold", "blocked_by"];

const LIMIT: Flag = Flag::value("limit", "n", "The most to show (default 100)");
const FIELDS: Flag = Flag::value(
    "fields",
    "a,b",
    "More columns: parent, labels, dependencies, assigned, owner",
);
const FULL: Flag = Flag::switch("full", "Show long texts whole");

fn limit(parsed: &Parsed) -> Result<Option<u32>, String> {
    let limit = match parsed.opt("limit") {
        Some(text) => parsed.number(text, "--limit")?,
        None => DEFAULT_LIMIT,
    };
    Ok(Some(limit))
}

/// The fields asked for with `--fields`, each one of `known`.
pub fn fields(parsed: &Parsed, known: &[&'static str]) -> Result<Vec<&'static str>, String> {
    let Some(asked) = parsed.opt("fields") else {
        return Ok(Vec::new());
    };
    let mut fields = Vec::new();
    for name in asked.split(',').filter(|name| !name.is_empty()) {
        let Some(known) = known.iter().find(|known| **known == name) else {
            let known = known.join(", ");
            return Err(format!(
                "unknown field {name:?} for --fields: one of {known}"
            ));
        };
        if !fields.contains(known) {
            fields.push(*known);
        }
    }
    Ok(fields)
}

fn change(parsed: &Parsed, at: usize, what: &str) -> Result<ChangeSeq, String> {
    parsed.number(parsed.arg(at), what).map(ChangeSeq)
}

fn claim(parsed: &Parsed) -> Result<ClaimNumber, String> {
    let Some(text) = parsed.opt("claim") else {
        return Err("--claim is required: the claim number of the brief".to_owned());
    };
    parsed.number(text, "--claim").map(ClaimNumber)
}

fn preview(action: Action, parsed: &Parsed) -> Result<Verb, String> {
    let bead = parsed.typed(0)?;
    Ok(Verb::Preview { action, bead })
}

const CLAIM: Flag = Flag::value("claim", "n", "The claim number the brief gave (required)");

/// Every command, in the order the help lists them.
pub static COMMANDS: &[Command] = &[
    // What a session does.
    Command {
        path: &["brief"],
        who: For::Agent,
        does: "Fetch the brief of the summon the session was started for, or of one it was pointed to",
        args: &[("summon", false)],
        flags: &[FULL],
        examples: &[
            "maykr brief",
            "maykr brief 41:r4-assign:sentinel@maykr/maykr-7",
        ],
        build: |p| {
            let summon = if p.args.is_empty() {
                None
            } else {
                Some(p.typed(0)?)
            };
            Ok(Verb::Brief { summon })
        },
    },
    Command {
        path: &["may-work"],
        who: For::Agent,
        does: "Ask whether the session may go on working; exit 1 when it may not",
        args: &[],
        flags: &[],
        examples: &["maykr may-work"],
        build: |_| Ok(Verb::MayWork {}),
    },
    Command {
        path: &["renew"],
        who: For::Agent,
        does: "Move the lease of the bead of the seat on",
        args: &[],
        flags: &[CLAIM],
        examples: &["maykr renew --claim 3"],
        build: |p| Ok(Verb::Renew { claim: claim(p)? }),
    },
    Command {
        path: &["release"],
        who: For::Agent,
        does: "Give the bead of the seat up",
        args: &[],
        flags: &[CLAIM],
        examples: &["maykr release --claim 3"],
        build: |p| Ok(Verb::Release { claim: claim(p)? }),
    },
    Command {
        path: &["report", "done"],
        who: For::Agent,
        does: "End the session: the work is done",
        args: &[],
        flags: &[Flag::value(
            "head",
            "commit",
            "The commit offered for landing",
        )],
        examples: &["maykr report done", "maykr report done --head 3f2a...c41d"],
        build: |p| {
            let head = p.typed_opt("head")?;
            Ok(Verb::Report {
                report: Report::Done { head },
            })
        },
    },
    Command {
        path: &["report", "waiting"],
        who: For::Agent,
        does: "End the session: the seat waits, for a bead, a seat or the Slayer",
        args: &[],
        flags: &[
            Flag::value("bead", "bead", "The bead waited for"),
            Flag::value("seat", "seat", "The seat waited for"),
            Flag::switch("slayer", "The Slayer is waited for"),
        ],
        examples: &[
            "maykr report waiting --bead maykr-12",
            "maykr report waiting --slayer",
        ],
        build: |p| {
            let on = match (p.typed_opt("bead")?, p.typed_opt("seat")?, p.has("slayer")) {
                (Some(bead), None, false) => WaitingOn::Bead { bead },
                (None, Some(seat), false) => WaitingOn::Seat { seat },
                (None, None, true) => WaitingOn::Slayer,
                _ => {
                    let one =
                        "say what the seat waits for: exactly one of --bead, --seat, --slayer";
                    return Err(one.to_owned());
                }
            };
            Ok(Verb::Report {
                report: Report::Waiting { on },
            })
        },
    },
    Command {
        path: &["report", "gave-up"],
        who: For::Agent,
        does: "End the session: the seat cannot do it",
        args: &[],
        flags: &[Flag::value("reason", "text", "Why (required)")],
        examples: &["maykr report gave-up --reason \"The test host is gone\""],
        build: |p| {
            let Some(reason) = p.opt("reason").filter(|reason| !reason.trim().is_empty()) else {
                return Err("--reason is required: say why".to_owned());
            };
            Ok(Verb::Report {
                report: Report::GaveUp {
                    reason: reason.to_owned(),
                },
            })
        },
    },
    Command {
        path: &["ack"],
        who: For::Agent,
        does: "Mark a mail of the seat as handled",
        args: &[("mail", true)],
        flags: &[],
        examples: &["maykr ack 57"],
        build: |p| {
            Ok(Verb::Ack {
                mail: change(p, 0, "<mail>")?,
            })
        },
    },
    Command {
        path: &["ask"],
        who: For::Agent,
        does: "Ask the Slayer for a decision about a bead; question and options may go to their phone: no secret in them",
        args: &[("bead", true), ("question", true)],
        flags: &[
            Flag::many(
                "option",
                "text",
                "An answer to choose from; give it once per option",
            ),
            Flag::value("recommend", "text", "The option recommended"),
        ],
        examples: &[
            "maykr ask maykr-7 \"Keep the old API?\" --option keep --option break --recommend keep",
        ],
        build: |p| {
            Ok(Verb::Ask {
                about: p.typed(0)?,
                question: p.arg(1).to_owned(),
                options: p.all("option").to_vec(),
                recommendation: p.opt("recommend").map(str::to_owned),
            })
        },
    },
    Command {
        path: &["decided"],
        who: For::Agent,
        does: "Write down what the Slayer decided in this session about an open question, and why; only what they said",
        args: &[("decision", true)],
        flags: &[
            Flag::value("option", "text", "The option they chose"),
            Flag::value("text", "text", "Their answer in words"),
            Flag::value("why", "text", "Their reason, where they gave one"),
        ],
        examples: &[
            "maykr decided maykr-12 --option keep --why \"Two teams still use it.\"",
            "maykr decided maykr-12 --text \"Neither: drop it.\"",
        ],
        build: |p| {
            if !p.has("option") && !p.has("text") {
                return Err("a decision needs --option, --text or both".to_owned());
            }
            Ok(Verb::Decided {
                decision: p.typed(0)?,
                option: p.opt("option").map(str::to_owned),
                text: p.opt("text").map(str::to_owned),
                why: p.opt("why").map(str::to_owned),
            })
        },
    },
    Command {
        path: &["notify"],
        who: For::Agent,
        does: "Put a reply or a notice for the Slayer on a bead",
        args: &[("bead", true), ("text", true)],
        flags: &[Flag::value(
            "kind",
            "kind",
            "reply or notice (default notice)",
        )],
        examples: &["maykr notify maykr-7 \"The plan is ready.\" --kind reply"],
        build: |p| {
            let kind = p.typed_opt("kind")?.unwrap_or(InboxKind::Notice);
            if kind == InboxKind::Decision {
                return Err(
                    "--kind is reply or notice; a decision is asked with `maykr ask`".to_owned(),
                );
            }
            Ok(Verb::Notify {
                bead: p.typed(0)?,
                kind,
                text: p.arg(1).to_owned(),
            })
        },
    },
    // What a session and the Slayer do alike.
    Command {
        path: &["inbox"],
        who: For::Both,
        does: "For a session the mail of its seat that is not handled; for the Slayer the Inbox",
        args: &[],
        flags: &[FULL],
        examples: &["maykr inbox"],
        build: |_| Ok(Verb::Inbox {}),
    },
    Command {
        path: &["post"],
        who: For::Both,
        does: "Send a post to a seat",
        args: &[("seat", true), ("text", true)],
        flags: &[Flag::value("about", "bead", "The bead the post is about")],
        examples: &["maykr post uac@maykr \"The model is in.\" --about maykr-7"],
        build: |p| {
            Ok(Verb::Post {
                to: p.typed(0)?,
                about: p.typed_opt("about")?,
                text: p.arg(1).to_owned(),
            })
        },
    },
    Command {
        path: &["reply"],
        who: For::Both,
        does: "Reply to a mail or a comment, by its number",
        args: &[("mail", true), ("text", true)],
        flags: &[],
        examples: &["maykr reply 57 \"Yes.\""],
        build: |p| {
            Ok(Verb::Reply {
                mail: change(p, 0, "<mail>")?,
                text: p.arg(1).to_owned(),
            })
        },
    },
    Command {
        path: &["show"],
        who: For::Both,
        does: "Show one bead, with what steering says about it and what the HUD says: state, next step, progress, tasks, what the plan lacks, whether the Slayer agreed",
        args: &[("bead", true)],
        flags: &[FULL],
        examples: &["maykr show maykr-7", "maykr show maykr-7 --full"],
        build: |p| Ok(Verb::Show { bead: p.typed(0)? }),
    },
    Command {
        path: &[board::WORD],
        who: For::Both,
        does: "List the missions as the HUD has them: section, state, tasks done, next step, a notice, and whether the Slayer agreed (\"you\" in it is the Slayer)",
        args: &[],
        flags: &[
            Flag::switch("cleared", "The cleared missions too"),
            Flag::switch("single", "The single tasks too, one by one"),
            Flag::value(
                "find",
                "text",
                "Only missions with this text in a title or an id, or in that of a task",
            ),
            Flag::value(
                "texts",
                "n",
                "The most beads whose texts are read, a request each (default 30)",
            ),
            FULL,
        ],
        examples: &["maykr board", "maykr board --cleared --single"],
        build: |p| {
            board::texts(p)?;
            Ok(board::all())
        },
    },
    Command {
        path: &["list"],
        who: For::Both,
        does: "List beads",
        args: &[],
        flags: &[
            Flag::value("kind", "kind", "idea, epic, task, bug, decision or tracker"),
            Flag::value("state", "state", "open, in_progress or closed"),
            Flag::value("label", "label", "Only beads with this label"),
            Flag::value("parent", "bead", "Only beads directly below this one"),
            Flag::value("assigned", "seat", "Only beads assigned to this seat"),
            LIMIT,
            Flag::value(
                "fields",
                "a,b",
                "More columns: parent, labels, dependencies, assigned, owner, steering, work (held, at work, may run, waits or without a go, as the HUD groups them)",
            ),
        ],
        examples: &[
            "maykr list --state open",
            "maykr list --parent maykr-1 --fields owner,steering",
        ],
        build: |p| {
            let fields = fields(p, LIST_FIELDS)?;
            Ok(Verb::List {
                kind: p.typed_opt("kind")?,
                state: p.typed_opt("state")?,
                label: p.opt("label").map(str::to_owned),
                parent: p.typed_opt("parent")?,
                assigned: p.typed_opt("assigned")?,
                steering: fields.contains(&STEERING) || fields.contains(&WORK),
                limit: limit(p)?,
            })
        },
    },
    Command {
        path: &["ready"],
        who: For::Both,
        does: "List the beads work could start on",
        args: &[],
        flags: &[LIMIT, FIELDS],
        examples: &["maykr ready"],
        build: |p| {
            fields(p, MORE_FIELDS)?;
            Ok(Verb::Ready { limit: limit(p)? })
        },
    },
    Command {
        path: &["waits"],
        who: For::Both,
        does: "Show who waits for whom, since when, why, and what to do about it: also what lacks only the go, a green head that nobody landed, and a seat without a bead",
        args: &[],
        flags: &[LIMIT],
        examples: &["maykr waits"],
        build: |p| Ok(Verb::Waits { limit: limit(p)? }),
    },
    Command {
        path: &["changes"],
        who: For::Both,
        does: "Follow what happens in one Project by number, oldest first (`maykr history` looks back by time)",
        args: &[],
        flags: &[
            Flag::value("since", "n", "Only changes after this number (default 0)"),
            Flag::value(
                "bead",
                "bead",
                "Only the changes of this bead, without what lies below it",
            ),
            Flag::value("limit", "n", "The most to show, the oldest (default 100)"),
        ],
        examples: &["maykr changes --since 120", "maykr changes --bead maykr-7"],
        build: |p| {
            let since = match p.opt("since") {
                Some(text) => p.number(text, "--since")?,
                None => 0,
            };
            Ok(Verb::Changes {
                since: ChangeSeq(since),
                bead: p.typed_opt("bead")?,
                limit: limit(p)?,
            })
        },
    },
    Command {
        path: &["history"],
        who: For::Both,
        does: "Look back by time over who did what, for the Slayer in every Project (`maykr changes` follows one by number)",
        args: &[],
        flags: &[
            Flag::value("bead", "bead", "Only this bead and everything below it"),
            Flag::value(
                "who",
                "actor",
                "Only what slayer, maykrd or a seat did; with a seat also the mail to it and what else names it",
            ),
            Flag::value(
                "since",
                "time",
                "Only from then on: a span (30m, 2h, 7d) or a time in UTC (2026-12-23T04:26:40Z)",
            ),
            Flag::value("limit", "n", "The most to show, the newest (default 100)"),
            FULL,
        ],
        examples: &[
            "maykr history --since 2h",
            "maykr history --bead maykr-1 --who slayer",
            "maykr history --who uac@maykr --since 1d --full",
            "maykr history --limit <total> --json",
        ],
        build: |p| {
            Ok(Verb::History {
                bead: p.typed_opt("bead")?,
                who: p.opt("who").map(history::who).transpose()?,
                since: p.opt("since").map(history::since).transpose()?,
                limit: limit(p)?,
            })
        },
    },
    Command {
        path: &["briefing"],
        who: For::Both,
        does: "Show the status card of the Project, with its age",
        args: &[],
        flags: &[FULL],
        examples: &["maykr briefing"],
        build: |_| Ok(Verb::Briefing {}),
    },
    Command {
        path: &["create"],
        who: For::Both,
        does: "Create a bead",
        args: &[("kind", true), ("title", true)],
        flags: &[
            Flag::value("description", "text", "Why and what"),
            Flag::value("acceptance", "text", "When it is done"),
            Flag::value("parent", "bead", "The bead it lies below"),
        ],
        examples: &[
            "maykr create task \"Add the model\" --parent maykr-1 --acceptance \"The check is green.\"",
        ],
        build: |p| {
            Ok(Verb::Create {
                kind: p.typed(0)?,
                title: p.arg(1).to_owned(),
                description: p.opt("description").unwrap_or_default().to_owned(),
                acceptance: p.opt("acceptance").unwrap_or_default().to_owned(),
                parent: p.typed_opt("parent")?,
            })
        },
    },
    Command {
        path: &["update"],
        who: For::Both,
        does: "Change the texts or the metadata of a bead, or the bead it lies below",
        args: &[("bead", true)],
        flags: &[
            Flag::value("title", "text", "A new title"),
            Flag::value("description", "text", "A new description"),
            Flag::value("acceptance", "text", "A new acceptance"),
            Flag::many(
                "set",
                "key=value",
                "A metadata entry to set; may be given more than once",
            ),
            Flag::many(
                "unset",
                "key",
                "A metadata entry to remove; may be given more than once",
            ),
            Flag::value(
                "parent",
                "bead",
                "Move it, with all that lies below it, below this bead; given alone. Where a go or a hold covers the bead, one below it or the new parent, only the Slayer moves it",
            ),
            Flag::switch(
                "no-parent",
                "Move it, with all that lies below it, out from under its parent; given alone",
            ),
        ],
        examples: &[
            "maykr update maykr-7 --title \"Add the model\"",
            "maykr update maykr-7 --set branch=model",
            "maykr update maykr-7 --parent maykr-3",
        ],
        build: |p| {
            let texts = ["title", "description", "acceptance", "set", "unset"];
            let texts = texts.iter().any(|flag| p.has(flag));
            let parent = p.typed_opt("parent")?;
            if parent.is_some() || p.has("no-parent") {
                if texts || (parent.is_some() && p.has("no-parent")) {
                    return Err(
                        "a move is a command of its own: give --parent or --no-parent alone"
                            .to_owned(),
                    );
                }
                return Ok(Verb::Move {
                    bead: p.typed(0)?,
                    parent,
                });
            }
            let mut set = BTreeMap::new();
            for entry in p.all("set") {
                let Some((key, value)) = entry.split_once('=').filter(|(key, _)| !key.is_empty())
                else {
                    return Err(format!("--set takes key=value, got {entry:?}"));
                };
                set.insert(key.to_owned(), value.to_owned());
            }
            let verb = Verb::Update {
                bead: p.typed(0)?,
                title: p.opt("title").map(str::to_owned),
                description: p.opt("description").map(str::to_owned),
                acceptance: p.opt("acceptance").map(str::to_owned),
                set,
                unset: p.all("unset").to_vec(),
            };
            if !texts {
                return Err("nothing to change: give --title, --description, --acceptance, --set, --unset, --parent or --no-parent".to_owned());
            }
            Ok(verb)
        },
    },
    Command {
        path: &[agreed::WORD],
        who: For::Both,
        does: "Mark that the Slayer agreed to a bead as it reads now, once you talked it through with them; each open task below needs its own mark. The HUD shows it and nothing else reads it: it is no go and no authority",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr agreed maykr-7"],
        // The bead is read first; the mark is made of what it says.
        build: |p| Ok(Verb::Show { bead: p.typed(0)? }),
    },
    Command {
        path: &["comment"],
        who: For::Both,
        does: "Write a comment on a bead, addressed to nobody",
        args: &[("bead", true), ("text", true)],
        flags: &[],
        examples: &["maykr comment maykr-7 \"The model needs a migration.\""],
        build: |p| {
            Ok(Verb::Comment {
                bead: p.typed(0)?,
                text: p.arg(1).to_owned(),
            })
        },
    },
    Command {
        path: &["label", "add"],
        who: For::Both,
        does: "Put a label on a bead (steering and the Inbox have their own commands)",
        args: &[("bead", true), ("label", true)],
        flags: &[],
        examples: &["maykr label add maykr-7 parser"],
        build: |p| {
            Ok(Verb::LabelAdd {
                bead: p.typed(0)?,
                label: p.arg(1).to_owned(),
            })
        },
    },
    Command {
        path: &["label", "remove"],
        who: For::Both,
        does: "Take a label off a bead",
        args: &[("bead", true), ("label", true)],
        flags: &[],
        examples: &["maykr label remove maykr-7 parser"],
        build: |p| {
            Ok(Verb::LabelRemove {
                bead: p.typed(0)?,
                label: p.arg(1).to_owned(),
            })
        },
    },
    Command {
        path: &["dep", "add"],
        who: For::Both,
        does: "Make a bead wait for another, in whatever Mission; once a go covers the bead that waits, only for what the same go covers, and else the Slayer does it",
        args: &[("bead", true), ("on", true)],
        flags: &[],
        examples: &["maykr dep add maykr-9 maykr-7"],
        build: |p| {
            Ok(Verb::DepAdd {
                bead: p.typed(0)?,
                on: p.typed(1)?,
            })
        },
    },
    Command {
        path: &["dep", "remove"],
        who: For::Both,
        does: "Stop a bead waiting for another",
        args: &[("bead", true), ("on", true)],
        flags: &[],
        examples: &["maykr dep remove maykr-9 maykr-7"],
        build: |p| {
            Ok(Verb::DepRemove {
                bead: p.typed(0)?,
                on: p.typed(1)?,
            })
        },
    },
    Command {
        path: &["assign"],
        who: For::Both,
        does: "Hand a bead to a seat",
        args: &[("bead", true), ("seat", true)],
        flags: &[],
        examples: &["maykr assign maykr-7 sentinel@maykr/maykr-7"],
        build: |p| {
            Ok(Verb::Assign {
                bead: p.typed(0)?,
                seat: p.typed(1)?,
            })
        },
    },
    Command {
        path: &["close"],
        who: For::Both,
        does: "Close a bead",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr close maykr-7"],
        build: |p| Ok(Verb::Close { bead: p.typed(0)? }),
    },
    Command {
        path: &["reopen"],
        who: For::Both,
        does: "Open a closed bead again",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr reopen maykr-7"],
        build: |p| Ok(Verb::Reopen { bead: p.typed(0)? }),
    },
    Command {
        path: &["land"],
        who: For::Both,
        does: "Put the head the gate judged green on the main line, with the login of the git here, or say why it does not land (coordinating role and Slayer)",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr land maykr-7"],
        build: |p| {
            Ok(Verb::Land {
                bead: p.typed(0)?,
                failed: None,
            })
        },
    },
    Command {
        path: &["forge", "credential"],
        who: For::Agent,
        does: "Check that the daemon hands this session a forge token for a repository; git itself asks through `maykr git-credential`",
        args: &[("repository", true)],
        flags: &[],
        examples: &["maykr forge credential forge.example/owner/name"],
        build: |p| {
            Ok(Verb::ForgeCredential {
                repository: p.typed(0)?,
            })
        },
    },
    Command {
        path: &["secret", "list"],
        who: For::Both,
        does: "List the secrets: the variable, what each is for, who may have it, whether it has a value; never the value",
        args: &[],
        flags: &[],
        examples: &["maykr secret list"],
        build: |_| Ok(Verb::SecretList {}),
    },
    Command {
        path: &["secret", "run"],
        who: For::Both,
        does: "Start a command with the secrets for one purpose in its environment; its output and its exit code are its own. Nothing is started while one that is due has no value. In a session `env` and `printenv` are refused: a nudge, no wall",
        args: &[("command...", true)],
        flags: &[Flag::value(
            "for",
            "name",
            "What the secrets are for, as `maykr secret list` says it (required)",
        )],
        examples: &["maykr secret run --for catalog -- catalog sync"],
        build: |p| match p.typed_opt("for")? {
            Some(purpose) => Ok(Verb::SecretEnv { purpose }),
            None => Err("--for is required: what the secrets are for".to_owned()),
        },
    },
    Command {
        path: &["steering", "explain"],
        who: For::Both,
        does: "Say why a bead would or would not run: go, hold, what it waits for, its owner",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr steering explain maykr-7"],
        build: |p| Ok(Verb::ExplainSteering { bead: p.typed(0)? }),
    },
    Command {
        path: &["rule", "explain"],
        who: For::Both,
        does: "Say what every rule makes of a change, by its number",
        args: &[("change", true)],
        flags: &[Flag::switch(
            "full",
            "Show the rules for other kinds of change too",
        )],
        examples: &["maykr rule explain 120"],
        build: |p| {
            Ok(Verb::ExplainRule {
                change: change(p, 0, "<change>")?,
            })
        },
    },
    Command {
        path: &["project", "list"],
        who: For::Both,
        does: "List the Projects",
        args: &[],
        flags: &[],
        examples: &["maykr project list"],
        build: |_| Ok(Verb::ProjectList {}),
    },
    Command {
        path: &["session", "list"],
        who: For::Both,
        does: "List the sessions on every Arena: what waits for somebody first, what has ended last",
        args: &[],
        flags: &[],
        examples: &["maykr session list"],
        build: |_| Ok(Verb::Sessions {}),
    },
    Command {
        path: &["session", "show"],
        who: For::Both,
        does: "Show what a session says and its screen; of a seat the one that runs, else the last that ended by itself",
        args: &[("seat|summon", true)],
        flags: &[],
        examples: &[
            "maykr session show sentinel@maykr/maykr-7",
            "maykr session show 41:r4-assign:sentinel@maykr/maykr-7",
        ],
        build: |p| {
            Ok(Verb::SessionShow {
                session: p.typed(0)?,
            })
        },
    },
    Command {
        path: &["session", "switch"],
        who: For::Slayer,
        does: "Go to a session: the app that is connected to the mux of its Arena is asked to show it; of a seat the one that runs, else the last that ended by itself",
        args: &[("seat|summon", true)],
        flags: &[],
        examples: &[
            "maykr session switch sentinel@maykr/maykr-7",
            "maykr session switch 41:r4-assign:sentinel@maykr/maykr-7",
        ],
        // The terminal is added in `run`: it comes from the environment.
        build: |p| {
            Ok(Verb::SessionSwitch {
                session: p.typed(0)?,
                asked_from: None,
            })
        },
    },
    Command {
        path: &["tool", "list"],
        who: For::Both,
        does: "List the tools the daemon drives: the version in use and the one that could be installed",
        args: &[],
        flags: &[],
        examples: &["maykr tool list"],
        build: |_| Ok(Verb::ToolList {}),
    },
    Command {
        path: &["health"],
        who: For::Both,
        does: "Ask whether the daemon answers; needs no token",
        args: &[],
        flags: &[],
        examples: &["maykr health"],
        build: |_| Ok(Verb::Health {}),
    },
    Command {
        path: &["guide"],
        who: For::Both,
        does: "List the guides and when to read each, or print one; asks the daemon nothing",
        args: &[("name", false)],
        flags: &[],
        examples: &["maykr guide", "maykr guide onboard"],
        // Answered by `guide::show`: a guide is text of the program.
        build: |_| Err("a guide asks the daemon nothing".to_owned()),
    },
    // What only the Slayer does.
    Command {
        path: &["login"],
        who: For::Slayer,
        does: "Prove to be the Slayer, once per device: ask for a challenge, then hand in its signature",
        args: &[],
        flags: &[
            Flag::value("challenge", "text", "The challenge the first step gave"),
            Flag::value("proof", "signature", "The signature of the challenge"),
            Flag::value(
                "device",
                "name",
                "What `maykr login list` calls this device (default: the name of the host)",
            ),
        ],
        examples: &[
            "maykr login",
            "maykr login --challenge <challenge> --proof <signature>",
        ],
        build: |p| match (p.opt("challenge"), p.opt("proof")) {
            (None, None) => Ok(Verb::Challenge {}),
            (Some(challenge), Some(proof)) => Ok(Verb::Login {
                challenge: challenge.to_owned(),
                proof: proof.to_owned(),
                device: p.opt("device").map(str::to_owned),
            }),
            _ => Err(
                "give --challenge and --proof together, or neither for a new challenge".to_owned(),
            ),
        },
    },
    Command {
        path: &["login", "list"],
        who: For::Slayer,
        does: "List the logins of the Slayer: the device, since when, when it was last used",
        args: &[],
        flags: &[],
        examples: &["maykr login list"],
        build: |_| Ok(Verb::LoginList {}),
    },
    Command {
        path: &["logout"],
        who: For::Slayer,
        does: "End the login of this device: the token is given back and dead afterwards",
        args: &[],
        flags: &[Flag::switch(
            "everywhere",
            "End every login of the Slayer on every device; the sessions go on",
        )],
        examples: &["maykr logout"],
        build: |p| {
            Ok(if p.has("everywhere") {
                Verb::LogoutEverywhere {}
            } else {
                Verb::Logout {}
            })
        },
    },
    Command {
        path: &["go"],
        who: For::Slayer,
        does: "Preview a go on a bead and what lies below; `maykr apply` does it",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr go maykr-1"],
        build: |p| preview(Action::Go, p),
    },
    Command {
        path: &["hold"],
        who: For::Slayer,
        does: "Preview a hold on a bead and what lies below; `maykr apply` does it",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr hold maykr-1"],
        build: |p| preview(Action::Hold, p),
    },
    Command {
        path: &["clear", "go"],
        who: For::Slayer,
        does: "Preview taking the go off a bead; `maykr apply` does it",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr clear go maykr-1"],
        build: |p| preview(Action::ClearGo, p),
    },
    Command {
        path: &["clear", "hold"],
        who: For::Slayer,
        does: "Preview taking the hold off a bead (the go stays); `maykr apply` does it",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr clear hold maykr-1"],
        build: |p| preview(Action::ClearHold, p),
    },
    Command {
        path: &["apply"],
        who: For::Slayer,
        does: "Do what a preview showed, by the token it gave; refused when the preview is stale",
        args: &[("token", true)],
        flags: &[],
        examples: &["maykr apply go:00c0ffee00c0ffee:maykr-1"],
        build: |p| {
            Ok(Verb::Apply {
                token: p.arg(0).to_owned(),
            })
        },
    },
    Command {
        path: &["answer"],
        who: For::Slayer,
        does: "Answer a decision: one of its options, a text, or both",
        args: &[("decision", true)],
        flags: &[
            Flag::value("option", "text", "The option chosen"),
            Flag::value("text", "text", "An answer in words"),
        ],
        examples: &[
            "maykr answer maykr-12 --option keep",
            "maykr answer maykr-12 --text \"Neither: drop it.\"",
        ],
        build: |p| {
            if !p.has("option") && !p.has("text") {
                return Err("an answer needs --option, --text or both".to_owned());
            }
            Ok(Verb::Answer {
                decision: p.typed(0)?,
                option: p.opt("option").map(str::to_owned),
                text: p.opt("text").map(str::to_owned),
            })
        },
    },
    Command {
        path: &["dismiss"],
        who: For::Slayer,
        does: "Take a reply or a notice out of the Inbox",
        args: &[("bead", true)],
        flags: &[],
        examples: &["maykr dismiss maykr-7"],
        build: |p| Ok(Verb::Dismiss { bead: p.typed(0)? }),
    },
    Command {
        path: &["notify", "list"],
        who: For::Slayer,
        does: "List the replies and notices that wait in the Inbox, without the decisions",
        args: &[],
        flags: &[FULL],
        examples: &["maykr notify list"],
        build: |_| Ok(Verb::Inbox {}),
    },
    Command {
        path: &["secret", "set"],
        who: For::Slayer,
        does: "Set the value of a secret that is declared. It comes from a pipe: `<password manager> | maykr secret set <name>`",
        args: &[("name", true)],
        flags: &[],
        examples: &["maykr secret set <name>"],
        // The value is no part of the command line (`secret::complete`).
        build: |p| {
            Ok(Verb::SecretSet {
                name: p.typed(0)?,
                value: SecretValue::new(""),
            })
        },
    },
    Command {
        path: &["project", "add"],
        who: For::Slayer,
        does: "Add a Project and create its work store",
        args: &[("key", true)],
        flags: &[],
        examples: &["maykr project add maykr"],
        build: |p| {
            Ok(Verb::ProjectAdd {
                project: p.typed(0)?,
            })
        },
    },
    Command {
        path: &["project", "adopt"],
        who: For::Slayer,
        does: "Show the old beads a Project would get, from the file the tool of its old store exported; with --apply the daemon copies them",
        args: &[("project", true), ("file", false)],
        flags: &[
            Flag::value(
                "from-store",
                "directory",
                "Have the tool of the old store in this directory make the file, and remove it afterwards",
            ),
            Flag::value(
                "old-tool",
                "path",
                "The tool of the old store (default: the one on your PATH)",
            ),
            Flag::switch(
                "apply",
                "Copy them. Nothing starts by it, and no bead comes twice",
            ),
        ],
        examples: &[
            "maykr project adopt widget --from-store <directory>",
            "maykr project adopt widget <file>",
            "maykr project adopt widget ../old.jsonl --apply",
        ],
        // Made in `adopt::plan`: it needs what reads the file, too.
        build: |_| Err("old beads are read from a file".to_owned()),
    },
    Command {
        path: &["onboard"],
        who: For::Slayer,
        does: "Show the new Project the checkout it is run in would be; with --apply the daemon writes it down and adds it",
        args: &[],
        flags: &[
            Flag::value(
                "key",
                "key",
                "The key of the Project (default: the name of its repository)",
            ),
            Flag::value(
                "remote",
                "address",
                "Where its repository is (default: `origin` of the checkout)",
            ),
            Flag::value(
                "base",
                "branch",
                "Its main line (default: the one of the remote, or main)",
            ),
            Flag::value(
                "check",
                "command",
                "The one command that must pass before work lands, run by /bin/sh in a clean tree",
            ),
            Flag::value(
                "time-limit",
                "seconds",
                "How long the check may take (default 1800)",
            ),
            Flag::value(
                "adopt",
                "file",
                "Bring its old beads along, from the file the tool of its old store exported",
            ),
            Flag::value(
                "adopt-from",
                "directory",
                "The same, and have that tool make the file from the old store in this directory",
            ),
            Flag::value(
                "old-tool",
                "path",
                "The tool of the old store (default: the one on your PATH)",
            ),
            Flag::switch("apply", "Write it down and add the Project"),
        ],
        examples: &[
            "maykr onboard --check \"<command>\"",
            "maykr onboard --check \"<command>\" --adopt-from .",
            "maykr onboard --key widget --remote git@forge.example:acme/widget.git --check \"mise run check\" --apply",
        ],
        // Made in `onboard::plan`: it needs the checkout, too.
        build: |_| Err("a Project is proposed from its checkout".to_owned()),
    },
    Command {
        path: &onboarding::OPEN,
        who: For::Slayer,
        does: "Show what the onboarding session of the repository at a path on the Arena would be opened with; with --apply the daemon opens it in that checkout, as the tab `onboard`, and you go there. It follows `maykr guide onboard` with you; the Project comes to be when it runs `maykr onboard --apply` on your yes. One that is open is not opened twice",
        args: &[("path", true)],
        flags: &[
            Flag::value(
                "key",
                "key",
                "The key of the Project (default: the prefix of its old store, else the name of its repository)",
            ),
            Flag::value(
                "remote",
                "name",
                "The remote of the checkout that is its repository, by name or address (default: origin)",
            ),
            Flag::value(
                "base",
                "branch",
                "Its main line (default: the one the checkout or the remote names, else main)",
            ),
            Flag::value(
                "arena",
                "name",
                "The Arena the path is on (default: the first that runs onboarding sessions)",
            ),
            Flag::value(
                "harness",
                "name",
                "The harness that runs the session (default: the one the UAC is opened with)",
            ),
            Flag::value(
                "yolo",
                "on|off",
                "on: it can do whatever the account it runs under can; off: it asks you before it writes or runs a command (default: as for the UAC)",
            ),
            Flag::switch(
                "no-old-beads",
                "Leave the beads of the checkout's old store where they are",
            ),
            Flag::switch("apply", "Open the session"),
        ],
        examples: &[
            "maykr onboard open ~/src/widget",
            "maykr onboard open ~/src/widget --key wd --yolo off --apply",
        ],
        // The terminal is added in `run`: it comes from the environment.
        build: onboarding::open,
    },
    Command {
        path: &onboarding::CLOSE,
        who: For::Slayer,
        does: "End the onboarding session of a key: its program is stopped and nothing of it is kept. The last step of `maykr guide onboard`; a Project that came of it stays",
        args: &[("key", true)],
        flags: &[],
        examples: &["maykr onboard close widget"],
        build: |p| Ok(Verb::OnboardClose { key: p.typed(0)? }),
    },
    Command {
        path: &opening::OPEN,
        who: For::Slayer,
        does: "Open a session of a role for you to talk to, in the mux of its Arena, and go there; it stays after a report, until `maykr seat leave`. One that is open is not opened twice: you go to that one. Without a role: list the roles you can open and what their role files propose",
        args: &[("role", false)],
        flags: &[
            Flag::value(
                "harness",
                "name",
                "The harness that runs it (default: the one its role file names)",
            ),
            Flag::value(
                "yolo",
                "on|off",
                "on: it can do whatever the account it runs under can, also while nobody looks; off: it asks you before what its role may not do (default: what its role file proposes)",
            ),
            Flag::value(
                "interactive",
                "on|off",
                "on: you talk with it at its window; off: it works alone, opens no question dialog and puts what it asks on beads (default: what its role file proposes)",
            ),
        ],
        examples: &[
            "maykr open",
            "maykr open uac",
            "maykr open uac --yolo off --project maykr",
            "maykr open pm --interactive off",
        ],
        // The terminal is added in `run`: it comes from the environment.
        build: |p| {
            if p.args.is_empty() {
                opening::no_choice(p)?;
                return Ok(Verb::Openings {});
            }
            Ok(Verb::SeatOpen {
                role: p.typed(0)?,
                harness: p.opt("harness").map(str::to_owned),
                yolo: opening::yolo(p)?,
                interactive: opening::interactive(p)?,
                asked_from: None,
            })
        },
    },
    Command {
        path: &["seat", "take"],
        who: For::Slayer,
        does: "Make the session you opened in this terminal the one of the role that coordinates the Project: run from inside that session, in a checkout of the Project or with --project",
        args: &[],
        flags: &[],
        examples: &["maykr seat take", "maykr seat take --project maykr"],
        // The terminal is added in `run`: it comes from the environment.
        build: |_| Ok(Verb::SeatTake { terminal: None }),
    },
    Command {
        path: &["seat", "leave"],
        who: For::Both,
        does: "Give back a seat that was taken by hand, or end the session the daemon opened for a seat; without a name the seat of this terminal, whose commands are the Slayer's again afterwards, and in any other terminal the seat of the role that coordinates the Project",
        args: &[("seat", false)],
        flags: &[],
        examples: &["maykr seat leave", "maykr seat leave uac@maykr"],
        build: |p| {
            let seat = if p.args.is_empty() {
                None
            } else {
                Some(p.typed(0)?)
            };
            Ok(Verb::SeatLeave { seat })
        },
    },
    Command {
        path: &["worktree", "show"],
        who: For::Slayer,
        does: "Show what the worktree of a seat holds and the remote does not have: what a discard would lose",
        args: &[("seat", true)],
        flags: &[],
        examples: &["maykr worktree show sentinel@maykr/maykr-7"],
        build: |p| Ok(Verb::WorktreeShow { seat: p.typed(0)? }),
    },
    Command {
        path: &["worktree", "discard"],
        who: For::Slayer,
        does: "Remove the worktree of a seat with everything in it, by the token `maykr worktree show` gave; refused while the seat works, and when what it holds has changed",
        args: &[("seat", true), ("token", true)],
        flags: &[],
        examples: &["maykr worktree discard sentinel@maykr/maykr-7 00c0ffee00c0ffee"],
        build: |p| {
            Ok(Verb::WorktreeDiscard {
                seat: p.typed(0)?,
                token: p.arg(1).to_owned(),
            })
        },
    },
    Command {
        path: &["tool", "check"],
        who: For::Slayer,
        does: "Run the acceptance check of the version of a tool in use; exit 1 when it does not pass",
        args: &[("name", true)],
        flags: &[TOOL_ARENA],
        examples: &[
            "maykr tool check mux",
            "maykr tool check mux --arena triton",
        ],
        build: |p| {
            Ok(Verb::ToolCheck {
                name: p.typed(0)?,
                arena: p.typed_opt("arena")?,
            })
        },
    },
    Command {
        path: &["tool", "upgrade"],
        who: For::Slayer,
        does: "Bring a tool to the version that could be installed: checked first, never while a session runs; exit 1 when it is not as it should be afterwards",
        args: &[("name", true)],
        flags: &[TOOL_ARENA],
        examples: &[
            "maykr tool upgrade mux",
            "maykr tool upgrade mux --arena triton",
        ],
        build: |p| {
            Ok(Verb::ToolUpgrade {
                name: p.typed(0)?,
                arena: p.typed_opt("arena")?,
            })
        },
    },
];

const TOOL_ARENA: Flag = Flag::value(
    "arena",
    "name",
    "Only on this Arena (default: every Arena that has the tool)",
);

/// The command with a path, for the tests and the hints.
pub fn command(path: &[&str]) -> Option<&'static Command> {
    COMMANDS.iter().find(|command| command.path == path)
}
