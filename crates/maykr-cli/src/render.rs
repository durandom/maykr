//! What the CLI prints for a reply: TOON, the fewest fields that let the
//! reader decide what to do next, and the next commands that make sense.

use std::fmt::Display;

use maykr_api::{
    AdoptedView, ApiError, BeadRow, BeadView, BriefView, BriefingView, EntryView, ErrorCode, Home,
    InboxView, MailView, PreviewView, Reply, RuleView, RulesView, SecretView, StaysOpen,
    SteeringView, SummonView, Verb, WaitView, WorktreeView,
};
use maykr_core::protocol::ADOPTED;
use maykr_core::rule::WhyNot;
use maykr_core::{
    Actor, ArenaName, Change, InboxKind, Landing, LeftOut, Link, ProjectKey, SecretState,
    Timestamp, VariableName,
};

use crate::again::{After, after};
use crate::args::{Command, Parsed};
use crate::credential::NOT_SHOWN;
use crate::seat;
use crate::toon::{CLIP, Cell, Toon, clip, span, time};
use crate::{adopt, board, onboard};
use crate::{commands, onboarding, opening, session};

/// How much of a text a row of a table shows before it cuts.
pub(crate) const ROW_CLIP: usize = 200;

/// How many comments a bead shows before it cuts.
const COMMENTS: usize = 10;

/// What the rendering of one reply knows of the call.
#[derive(Debug, Clone, Copy)]
pub struct Ctx<'a> {
    pub command: &'a Command,
    pub parsed: &'a Parsed,
    /// The Project named with `--project`: the hints carry it on.
    pub project: Option<&'a str>,
    /// The call went with the token of a seat taken by hand in this
    /// terminal.
    pub by_hand: bool,
    /// What the HUD says of the bead that is shown.
    pub page: Option<&'a board::Page>,
}

impl Ctx<'_> {
    /// A next step: `` Run `maykr <command>` <to what end> ``.
    pub(crate) fn run(&self, command: &str, why: &str) -> String {
        match self.project {
            Some(project) => format!("Run `maykr {command} --project {project}` {why}"),
            None => format!("Run `maykr {command}` {why}"),
        }
    }

    /// What to do when the daemon did not answer in time.
    pub(crate) fn no_answer(&self, verb: &Verb) -> String {
        let still = "The daemon may still be doing it: it does one request after the other.";
        match after(verb) {
            After::AskAgain => {
                format!("{still} The request changes nothing: it is safe to ask again")
            }
            After::Look { command, shows } => format!(
                "{still} Do not repeat it blindly. {}; that is safe to ask again and again",
                self.run(&command, &format!("to see {shows}"))
            ),
            After::Twice { comes_to } => {
                format!("{still} It is safe to ask again: {comes_to}")
            }
            After::GoOn { command, shows } => format!(
                "{still} Run `maykr {command}` to see {shows}, or run the same command again: no \
                 bead comes twice"
            ),
        }
    }

    /// Whether the command has the tool of an old store export them.
    fn exports(&self) -> bool {
        adopt::runs_the_tool(self.command.path, self.parsed)
    }

    /// Whether the command brings old beads.
    fn adopts(&self) -> bool {
        self.is(&adopt::WORDS)
            || self.parsed.has(onboard::ADOPT)
            || self.parsed.has(adopt::ADOPT_FROM)
    }

    fn full(&self) -> bool {
        self.parsed.has("full")
    }

    fn is(&self, path: &[&str]) -> bool {
        self.command.path == path
    }
}

pub(crate) fn at(when: Timestamp) -> String {
    time(when.unix_millis())
}

/// The members of a list in one cell.
pub(crate) fn joined<T: Display>(items: &[T]) -> Cell {
    let items: Vec<String> = items.iter().map(ToString::to_string).collect();
    Cell::text(items.join("|"))
}

/// The JSON form of a tagged value as words: its type, then `key=value`
/// for what it carries, a long value cut.
fn words(value: serde_json::Result<serde_json::Value>) -> String {
    clipped_words(value, false).0
}

/// The same, and whether a value was cut. `full` cuts none.
fn clipped_words(value: serde_json::Result<serde_json::Value>, full: bool) -> (String, bool) {
    use serde_json::Value;
    let Ok(Value::Object(fields)) = value else {
        return (String::new(), false);
    };
    let mut words = Vec::new();
    let mut cut = false;
    if let Some(Value::String(kind)) = fields.get("type") {
        words.push(kind.clone());
    }
    for (key, value) in &fields {
        let text = match value {
            _ if key == "type" => continue,
            Value::Null => continue,
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let (text, clipped) = clip(&text, 60, full);
        cut |= clipped;
        words.push(format!("{key}={text}"));
    }
    (words.join(" "), cut)
}

fn change_row(change: &Change) -> Vec<Cell> {
    vec![
        Cell::bare(change.seq),
        Cell::text(&change.bead),
        Cell::text(&change.actor),
        Cell::text(at(change.at)),
        Cell::text(words(serde_json::to_value(&change.what))),
    ]
}

/// The text of a reply and the next steps.
pub fn reply(reply: &Reply, ctx: &Ctx) -> String {
    let mut out = Toon::new();
    let mut hints = Vec::new();
    match reply {
        Reply::Health { version } => {
            out.plain(0, "daemon", "ok").text(0, "version", version);
        }
        Reply::Challenge { challenge, until } => {
            out.text(0, "challenge", challenge);
            out.text(0, "until", at(*until));
            let login = "login --challenge <challenge> --proof <signature>";
            hints.push(ctx.run(login, "with the signature of the challenge by your key"));
        }
        // Only where the login could not be kept on the device: inside a
        // session's environment, or without a home directory.
        Reply::Session { token } => {
            out.text(0, "token", token);
            hints.push(
                "The login was not kept on this device: MAYKR_TOKEN or MAYKR_TOKEN_FILE is set here, a seat was taken by hand in this terminal, or there is no home directory"
                    .to_owned(),
            );
            hints.push(ctx.run("logout", "with this token to give it back"));
        }
        Reply::LoggedOut => {
            out.plain(0, "logout", "done, the token is dead");
        }
        Reply::LoggedOutEverywhere { logins } => {
            out.plain(
                0,
                "logout",
                format!("done, {logins} logins ended on every device"),
            );
            hints.push(ctx.run("login", "to log in again on this device"));
        }
        Reply::Logins { logins } => {
            let rows: Vec<Vec<Cell>> = logins
                .iter()
                .map(|login| {
                    vec![
                        Cell::text(&login.device),
                        Cell::text(at(login.since)),
                        Cell::text(at(login.used)),
                        Cell::bare(login.this),
                    ]
                })
                .collect();
            out.table(
                0,
                "logins",
                &["device", "since", "last_used", "this"],
                &rows,
            );
            hints.push(ctx.run("logout --everywhere", "to end all of them"));
        }
        Reply::Home(home) => self::home(&mut out, &mut hints, home, ctx),
        Reply::Brief(brief) => self::brief(&mut out, &mut hints, brief, ctx),
        Reply::Reported {
            seat,
            recorded_on,
            stays_open,
            goes_on,
        } => {
            out.plain(0, "report", "recorded").text(0, "seat", seat);
            out.maybe(0, "recorded_on", recorded_on.as_ref());
            if let Some(StaysOpen { bead, head }) = stays_open {
                out.text(0, "bead", format!("{bead} stays open"));
                out.text(
                    0,
                    "why",
                    format!(
                        "its head {head} was reported done and has not landed; the bead closes when it lands"
                    ),
                );
            }
            if *goes_on && ctx.by_hand {
                out.plain(0, "session", "goes on, the seat stays taken by hand");
                hints.push(ctx.run("seat leave", "to give the seat back"));
            } else if *goes_on {
                // A leave would end the session that reads this.
                let stays = "goes on, the Slayer opened it and it stays until he leaves the seat";
                out.plain(0, "session", stays);
            } else {
                out.plain(0, "session", "ended, its token is dead");
            }
        }
        Reply::Work { allowed, why } => {
            out.plain(0, "work", if *allowed { "allowed" } else { "stopped" });
            if let Some(why) = why {
                out.plain(0, "code", why.code).text(0, "why", &why.message);
                hints.push("Stop working now and end the turn; work goes on when the daemon wakes the seat".to_owned());
            }
        }
        Reply::Renewed {
            bead,
            claim,
            lease_until,
        } => {
            out.text(0, "renewed", bead).plain(0, "claim", claim);
            out.text(0, "lease_until", at(*lease_until));
        }
        Reply::Released { bead } => {
            out.text(0, "released", bead);
        }
        Reply::Posted { mail } => {
            out.plain(0, "posted", mail);
        }
        Reply::Mail { mail } => self::mail(&mut out, &mut hints, 0, mail, ctx),
        Reply::Acked { mail } => {
            out.plain(0, "acked", mail);
        }
        Reply::Asked { decision } => {
            out.text(0, "asked", decision);
            let wait = format!("report waiting --bead {decision}");
            hints.push(ctx.run(&wait, "to end the session until the Slayer answers"));
        }
        Reply::Notified { bead } => {
            out.text(0, "notified", bead);
        }
        Reply::Inbox { items } => inbox(&mut out, &mut hints, items, ctx),
        Reply::Answered { decision } => {
            out.text(0, "answered", decision);
        }
        Reply::Dismissed { bead } => {
            out.text(0, "dismissed", bead);
        }
        Reply::Bead(bead) => {
            self::bead(&mut out, &mut hints, bead, ctx);
            if let Some(page) = ctx.page {
                page.toon(&mut out, &mut hints, ctx);
            }
        }
        Reply::Beads { total, beads } => self::beads(&mut out, &mut hints, *total, beads, ctx),
        Reply::Waits {
            total,
            unknown,
            waits,
        } => self::waits(&mut out, &mut hints, (*total, waits), unknown, ctx),
        Reply::Changes { total, changes, .. } => {
            let bead = ctx.parsed.opt("bead");
            if changes.is_empty() {
                let since = ctx.parsed.opt("since").unwrap_or("0");
                let of = bead.map_or_else(String::new, |bead| format!(" of {bead}"));
                out.plain(0, "changes", format!("0 changes{of} after {since}"));
            } else {
                out.plain(0, "count", format!("{} of {total} total", changes.len()));
                let rows: Vec<Vec<Cell>> = changes.iter().map(change_row).collect();
                out.table(0, "changes", &["seq", "bead", "actor", "at", "what"], &rows);
                if let Some(last) = changes.last().filter(|_| changes.len() < *total as usize) {
                    let of = bead.map_or_else(String::new, |bead| format!(" --bead {bead}"));
                    let next = format!("changes --since {}{of}", last.seq);
                    hints.push(ctx.run(&next, "for the next ones"));
                }
                hints.push(ctx.run("rule explain <seq>", "to see what the rules make of one"));
            }
        }
        Reply::History { total, entries } => {
            history(&mut out, &mut hints, *total, entries, ctx);
        }
        Reply::Briefing(card) => briefing(&mut out, &mut hints, card, ctx),
        Reply::Created { bead } => {
            out.text(0, "created", bead);
            hints.push(ctx.run(&format!("show {bead}"), "to see it"));
        }
        Reply::Written { bead, changed } => {
            out.text(0, "bead", bead);
            if *changed {
                out.plain(0, "changed", "true");
            } else {
                out.plain(0, "changed", "false (no-op: it was so already)");
            }
        }
        Reply::Landing { bead, landing } => {
            let (state, head) = match landing {
                Landing::Landed { head, .. } => ("landed", head),
                Landing::May(may) => ("may land", &may.head),
                Landing::Waits { head, .. } => ("waits", head),
            };
            out.text(0, "landing", state).text(0, "bead", bead);
            out.text(0, "head", head);
            match landing {
                Landing::Landed { commit, .. } => {
                    out.text(0, "on_main", commit);
                }
                Landing::Waits { why, .. } => {
                    out.text(0, "why", why);
                }
                Landing::May(_) => {}
            }
        }
        Reply::ForgeCredential {
            repository,
            username,
            secret,
            expires,
        } => {
            out.text(0, "repository", repository);
            out.text(0, "username", username).text(0, "secret", secret);
            out.plain(0, "expires", at(*expires));
            hints.push(
                "`git` gets the token by itself: in a session it asks `maykr git-credential`"
                    .to_owned(),
            );
        }
        Reply::Secrets { secrets } => self::secrets(&mut out, &mut hints, secrets),
        Reply::SecretEnv { env, elsewhere } => {
            let names: Vec<&VariableName> = env.keys().collect();
            out.list(0, "variables", &names);
            out.plain(0, "values", NOT_SHOWN);
            out.list(0, "elsewhere", elsewhere);
        }
        Reply::SecretSet { name } => {
            out.text(0, "secret", name).plain(0, "value", "set");
            hints.push(ctx.run("secret list", "to see it"));
        }
        Reply::Preview(preview) => self::preview(&mut out, &mut hints, preview, ctx),
        Reply::Applied { action, bead } => {
            out.plain(0, "applied", action).text(0, "bead", bead);
            let explain = format!("steering explain {bead}");
            hints.push(ctx.run(&explain, "to see what is in effect now"));
        }
        Reply::Steering(why) => steering(&mut out, 0, why),
        Reply::Rules(rules) => self::rules(&mut out, &mut hints, rules, ctx),
        Reply::ProjectAdded {
            project,
            created,
            tracker,
        } => {
            out.text(0, "project", project);
            if *created {
                out.plain(0, "created", "true");
            } else {
                out.plain(0, "created", "false (no-op: it was there already)");
            }
            out.text(0, "tracker", tracker);
            let create = format!("create epic \"<title>\" --project {project}");
            hints.push(format!("Run `maykr {create}` to plan the first Mission"));
        }
        Reply::ProjectDeclared {
            project,
            created,
            tracker,
            files,
            adopted,
            left_out,
        } => {
            out.text(0, "project", project);
            if *created {
                out.plain(0, "created", "true");
            } else {
                out.plain(0, "created", "false (no-op: it was there already)");
            }
            out.text(0, "tracker", tracker);
            let rows: Vec<Vec<Cell>> = files
                .iter()
                .map(|placed| {
                    let how = if placed.written { "written" } else { "kept" };
                    vec![Cell::text(&placed.file), Cell::text(how)]
                })
                .collect();
            out.table(0, "files", &["file", "state"], &rows);
            if files.iter().any(|placed| !placed.written) {
                hints.push(
                    "A file that was there was kept as it is, whatever was declared now".to_owned(),
                );
            }
            if let Some(adopted) = adopted {
                self::adopted(&mut out, &mut hints, project, adopted, left_out);
            }
            let create = format!("create epic \"<title>\" --project {project}");
            hints.push(format!("Run `maykr {create}` to plan the first Mission"));
            // Onboarding opens no session by itself: it is one more command.
            hints.push(slayer_only(&format!(
                "Run `maykr open uac --project {project}` to open the UAC and talk to it about \
                 the Project"
            )));
        }
        Reply::ProjectAdopted {
            project,
            adopted,
            left_out,
        } => {
            out.text(0, "project", project);
            self::adopted(&mut out, &mut hints, project, adopted, left_out);
        }
        Reply::Projects { projects } => {
            if projects.is_empty() {
                out.plain(0, "projects", "0 Projects, none was added yet");
                hints
                    .push("Run `maykr onboard` in the checkout of a Project to add one".to_owned());
            } else {
                out.list(0, "projects", projects);
            }
        }
        Reply::Worktree(held) => worktree(&mut out, &mut hints, held, ctx),
        Reply::WorktreeDiscarded { seat } => {
            out.text(0, "discarded", format!("the worktree of {seat}"));
        }
        Reply::Sessions {
            arenas,
            sessions,
            problems,
        } => {
            session::list(&mut out, &mut hints, arenas, sessions, ctx);
            session::not_listed(&mut out, problems);
        }
        Reply::SessionShown { session, screen } => {
            session::show(&mut out, &mut hints, session, screen, ctx);
        }
        Reply::SessionSwitched(switched) => {
            opening::switched(&mut out, &mut hints, switched, ctx);
        }
        Reply::Tools { tools } => self::tools(&mut out, &mut hints, tools),
        Reply::ToolChecks { checks } => tool_checks(&mut out, &mut hints, checks, ctx),
        Reply::ToolUpgrades { upgrades } => tool_upgrades(&mut out, &mut hints, upgrades, ctx),
        Reply::SeatTaken(taken) => {
            out.text(0, "seat", &taken.seat);
            out.text(0, "arena", &taken.arena);
            out.text(0, "terminal", &taken.terminal);
            out.text(0, "tracker", &taken.tracker);
            out.plain(0, "token", "kept for this terminal alone, not shown");
            if !taken.prompt.is_empty() {
                out.text(0, "prompt", &taken.prompt);
            }
            out.lines("by_hand", &seat::BY_HAND.map(str::to_owned));
            hints.push(ctx.run("inbox", "to read the mail that waits for the seat"));
            hints.push(ctx.run("brief", "to see the summons that wait"));
            hints.push(ctx.run("seat leave", "to give the seat back"));
        }
        Reply::Openings { openings } => opening::list(&mut out, &mut hints, openings, ctx),
        Reply::SeatOpened(opened) => opening::opened(&mut out, &mut hints, opened, ctx),
        // Shown by `onboarding::preview`, with what was chosen laid over it.
        Reply::OnboardLook(_) => {}
        Reply::OnboardOpened(opened) => onboarding::opened(&mut out, &mut hints, opened, ctx),
        Reply::OnboardClosed {
            key,
            was_open,
            hidden,
        } => onboarding::closed(&mut out, &mut hints, key, *was_open, *hidden),
        Reply::SeatLeft {
            seat,
            was_taken,
            stops,
        } => {
            out.text(0, "seat", seat);
            if *was_taken {
                out.plain(0, "left", "true");
                if *stops {
                    let ends = "ends, the daemon stops its program in a moment";
                    out.plain(0, "session", ends);
                }
                hints.push(
                    "The daemon starts a session of its own for the seat when work comes for it"
                        .to_owned(),
                );
            } else {
                let unfilled = "false (no-op: it was neither taken by hand nor opened)";
                out.plain(0, "left", unfilled);
            }
        }
        Reply::Summons { summons } => self::summons(&mut out, &mut hints, summons, ctx),
    }
    out.help(&hints);
    out.finish()
}

/// A next step that is the Slayer's to take. An agent that was started by
/// hand reads it too, and nothing refuses it that step.
pub(crate) fn slayer_only(step: &str) -> String {
    format!("{step} (Slayer only)")
}

/// The summons that wait for a seat the Slayer filled.
fn summons(out: &mut Toon, hints: &mut Vec<String>, summons: &[SummonView], ctx: &Ctx) {
    if summons.is_empty() {
        out.plain(0, "summons", "0 wait for this seat");
        hints.push(ctx.run("inbox", "to read the mail of the seat"));
        return;
    }
    let rows: Vec<Vec<Cell>> = summons
        .iter()
        .map(|waits| {
            vec![
                Cell::text(&waits.summon),
                Cell::text(&waits.bead),
                Cell::text(&waits.reason),
                Cell::bare(waits.received),
            ]
        })
        .collect();
    let fields = ["summon", "bead", "reason", "received"];
    out.table(0, "summons", &fields, &rows);
    match summons.iter().find(|waits| !waits.received) {
        Some(next) => hints.push(ctx.run(
            &format!("brief {}", next.summon),
            "to fetch it: the brief is the receipt of the summon",
        )),
        None => hints.push(ctx.run(
            "report done|waiting|gave-up",
            "when what you fetched is done: the seat stays yours",
        )),
    }
}

/// What came of old beads that were handed in. Every one that did not come
/// over is named, and every link that was not made.
fn adopted(
    out: &mut Toon,
    hints: &mut Vec<String>,
    project: &ProjectKey,
    adopted: &AdoptedView,
    left_out: &[LeftOut],
) {
    let (open, closed) = (adopted.open as usize, adopted.closed as usize);
    out.plain(0, "adopted", adopt::count(open, closed));
    out.plain(0, "there_already", adopted.there);
    adopt::left_out(out, left_out);
    if !adopted.taken.is_empty() {
        out.list(0, "taken", &adopted.taken);
        hints.push(
            "An id in `taken` belongs to another bead here: the old one did not come over"
                .to_owned(),
        );
    }
    if !adopted.dropped.is_empty() {
        let row = |link: &Link| vec![Cell::text(&link.from), Cell::text(&link.to)];
        let rows: Vec<Vec<Cell>> = adopted.dropped.iter().map(row).collect();
        out.table(0, "dropped", &["from", "to"], &rows);
        hints.push(
            "A link in `dropped` was not made: the other bead did not come over, or one of them \
             would wait for itself"
                .to_owned(),
        );
    }
    if let Some(why) = &adopted.not_cleaned {
        out.text(0, "not_cleaned", why);
        hints.push(
            "The beads are there. Only the clean of the store after them failed: it takes more \
             room on the disk until old beads come over the next time"
                .to_owned(),
        );
    }
    hints.push(format!(
        "Run `maykr list --label {ADOPTED} --state open --project {project}`. Nothing starts \
         without a go"
    ));
}

fn home(out: &mut Toon, hints: &mut Vec<String>, home: &Home, ctx: &Ctx) {
    out.text(0, "you", &home.actor);
    out.maybe(0, "summon", home.summon.as_ref());
    if home.projects.is_empty() {
        out.plain(0, "projects", "0 Projects, none was added yet");
    } else {
        out.list(0, "projects", &home.projects);
    }
    match &home.actor {
        Actor::Seat { .. } => {
            let mail = home.mail.unwrap_or(0);
            out.plain(0, "mail", format!("{mail} not handled"));
            hints.push(ctx.run("brief", "to fetch what the seat was woken for"));
            if mail > 0 {
                hints.push(ctx.run("inbox", "to read the mail"));
            }
            hints.push(ctx.run(
                "report done",
                "when the work is done (see `maykr report --help`)",
            ));
        }
        _ => {
            let waiting = home.inbox.unwrap_or(0);
            out.plain(0, "inbox", format!("{waiting} waiting"));
            // First, whoever asks: nobody can tell such an agent from the
            // Slayer, with a login or without one.
            hints.push(
                "Run `maykr guide no-seat` first if you are an agent: the daemon takes you for the Slayer"
                    .to_owned(),
            );
            if home.projects.is_empty() {
                hints.push("Run `maykr onboard` in the checkout of a Project to add it".to_owned());
            } else {
                if waiting > 0 {
                    hints.push(ctx.run("inbox", "to see what waits for you"));
                }
                hints.push(ctx.run("ready", "to see the work that could start"));
                hints.push(ctx.run("go <bead>", "to preview a go"));
            }
        }
    }
    hints.push("Run `maykr --help` for every command".to_owned());
}

fn mail_rows(mail: &[MailView], full: bool) -> (Vec<Vec<Cell>>, bool) {
    let mut cut = false;
    let rows = mail.iter().map(|mail| {
        let (text, clipped) = clip(&mail.text, ROW_CLIP, full);
        cut |= clipped;
        vec![
            Cell::bare(mail.id),
            Cell::text(&mail.about),
            Cell::text(&mail.from),
            Cell::text(at(mail.at)),
            Cell::text(text),
        ]
    });
    (rows.collect(), cut)
}

const MAIL_FIELDS: &[&str] = &["id", "about", "from", "at", "text"];

fn mail(out: &mut Toon, hints: &mut Vec<String>, indent: usize, mail: &[MailView], ctx: &Ctx) {
    if mail.is_empty() {
        out.plain(indent, "mail", "0 not handled for this seat");
        return;
    }
    let (rows, cut) = mail_rows(mail, ctx.full());
    out.table(indent, "mail", MAIL_FIELDS, &rows);
    if cut {
        hints.push(ctx.run("inbox --full", "for the complete texts"));
    }
    hints.push(ctx.run("ack <id>", "when a mail is handled"));
    hints.push(ctx.run("reply <id> \"<text>\"", "to answer its author"));
}

fn brief(out: &mut Toon, hints: &mut Vec<String>, brief: &BriefView, ctx: &Ctx) {
    out.open(0, "brief");
    out.text(1, "summon", &brief.summon);
    out.text(1, "seat", &brief.seat);
    out.text(1, "session", &brief.session);
    out.text(1, "bead", &brief.bead);
    out.text(1, "title", &brief.title);
    out.text(1, "reason", &brief.reason);
    match brief.claim {
        Some(claim) => out.plain(1, "claim", claim),
        None => out.plain(1, "claim", "none (this seat owns no bead)"),
    };
    if brief.mail.is_empty() {
        out.plain(1, "mail", "0 not handled for this seat");
    } else {
        let (rows, cut) = mail_rows(&brief.mail, ctx.full());
        out.table(1, "mail", MAIL_FIELDS, &rows);
        if cut {
            hints.push(ctx.run("brief --full", "for the complete texts"));
        }
        hints.push(ctx.run("ack <id>", "when a mail is handled"));
    }
    hints.push(ctx.run(&format!("show {}", brief.bead), "for the bead"));
    hints.push(ctx.run(
        "report done|waiting|gave-up",
        "to end the session; without a report it counts as crashed",
    ));
    hints.push(
        "What you found or need goes out with `maykr post|ask|notify`: nobody reads the chat"
            .to_owned(),
    );
}

fn inbox(out: &mut Toon, hints: &mut Vec<String>, items: &[InboxView], ctx: &Ctx) {
    let notes_only = ctx.is(&["notify", "list"]);
    let items: Vec<&InboxView> = items
        .iter()
        .filter(|item| !notes_only || item.kind != InboxKind::Decision)
        .collect();
    if items.is_empty() {
        if notes_only {
            out.plain(0, "notes", "0 replies and notices wait for the Slayer");
        } else {
            out.plain(0, "inbox", "0 items wait for the Slayer");
        }
        return;
    }
    let mut cut = false;
    let mut decisions = false;
    let rows: Vec<Vec<Cell>> = items
        .iter()
        .map(|item| {
            let (text, clipped) = clip(&item.text, ROW_CLIP, ctx.full());
            cut |= clipped;
            decisions |= item.kind == InboxKind::Decision;
            let mut row = vec![
                Cell::text(&item.project),
                Cell::text(&item.bead),
                Cell::text(item.kind),
                Cell::text(text),
            ];
            if !notes_only {
                row.push(joined(&item.options));
                row.push(Cell::maybe(item.recommendation.as_ref()));
            }
            row
        })
        .collect();
    if notes_only {
        out.table(0, "notes", &["project", "bead", "kind", "text"], &rows);
    } else {
        let fields = ["project", "bead", "kind", "text", "options", "recommended"];
        out.table(0, "inbox", &fields, &rows);
    }
    if cut {
        let again = format!("{} --full", ctx.command.name());
        hints.push(ctx.run(&again, "for the complete texts"));
    }
    if decisions {
        let answer = "answer <bead> --option <option> --project <project>";
        hints.push(slayer_only(&format!("Run `maykr {answer}` to decide")));
    }
    if items.iter().any(|item| item.kind != InboxKind::Decision) {
        let dismiss = "dismiss <bead> --project <project>";
        hints.push(slayer_only(&format!(
            "Run `maykr {dismiss}` when a reply or notice is read"
        )));
    }
}

fn steering(out: &mut Toon, indent: usize, why: &SteeringView) {
    if indent == 0 {
        out.text(0, "bead", &why.bead).plain(0, "state", why.state);
    }
    out.plain(indent, "would_run", why.would_run);
    out.text(indent, "go", &why.go);
    match &why.hold {
        Some(from) => out.text(indent, "hold", format!("hold from {from}")),
        None => out.plain(indent, "hold", "no hold"),
    };
    if !why.blocked_by.is_empty() {
        out.list(indent, "waits_for", &why.blocked_by);
    }
    if indent == 0 {
        match &why.owner {
            Some(owner) => out.text(0, "owner", owner),
            None => out.plain(0, "owner", "none"),
        };
    }
}

fn bead(out: &mut Toon, hints: &mut Vec<String>, bead: &BeadView, ctx: &Ctx) {
    let full = ctx.full();
    let mut cut = false;
    let mut long = |out: &mut Toon, key: &str, text: &str| {
        if !text.is_empty() {
            let (text, clipped) = clip(text, CLIP, full);
            cut |= clipped;
            out.text(1, key, text);
        }
    };
    out.open(0, "bead");
    out.text(1, "id", &bead.id).plain(1, "kind", bead.kind);
    out.plain(1, "state", bead.state)
        .text(1, "title", &bead.title);
    out.maybe(1, "parent", bead.parent.as_ref());
    if bead.children > 0 {
        let below = format!("{} below, {} not closed", bead.children, bead.children_open);
        out.plain(1, "children", below);
    }
    if !bead.labels.is_empty() {
        out.list(1, "labels", &bead.labels);
    }
    if !bead.dependencies.is_empty() {
        out.list(1, "dependencies", &bead.dependencies);
    }
    out.maybe(1, "assigned", bead.assigned.as_ref());
    if let Some(owner) = &bead.owner {
        out.text(1, "owner", &owner.seat)
            .plain(1, "claim", owner.claim);
        out.text(1, "lease_until", at(owner.lease_until));
    }
    steering(out, 1, &bead.steering);
    long(out, "description", &bead.description);
    long(out, "acceptance", &bead.acceptance);
    if !bead.metadata.is_empty() {
        out.open(1, "metadata");
        for (key, value) in &bead.metadata {
            let (value, clipped) = clip(value, CLIP, full);
            cut |= clipped;
            out.text(2, key, value);
        }
    }
    let total = bead.comments.len();
    let shown = if full { total } else { total.min(COMMENTS) };
    if total > 0 {
        let rows: Vec<Vec<Cell>> = bead.comments[total - shown..]
            .iter()
            .map(|comment| {
                let (text, clipped) = clip(&comment.text, CLIP, full);
                cut |= clipped;
                vec![
                    Cell::bare(comment.seq),
                    Cell::text(&comment.author),
                    Cell::text(at(comment.at)),
                    Cell::maybe(comment.to.as_ref()),
                    Cell::text(text),
                ]
            })
            .collect();
        if shown < total {
            out.plain(1, "comments_shown", format!("the last {shown} of {total}"));
        }
        out.table(1, "comments", &["seq", "author", "at", "to", "text"], &rows);
    }
    if cut || shown < total {
        let again = format!("show {} --full", bead.id);
        hints.push(ctx.run(&again, "for the complete texts and every comment"));
    }
}

/// What steering makes of a bead, in `STEERING_COLUMNS`.
fn steering_cells(steering: Option<&SteeringView>) -> [Cell; 4] {
    let Some(says) = steering else {
        return [(); 4].map(|()| Cell::text("unknown"));
    };
    [
        Cell::bare(says.would_run),
        Cell::text(&says.go),
        Cell::maybe(says.hold.as_ref()),
        joined(&says.blocked_by),
    ]
}

fn beads(out: &mut Toon, hints: &mut Vec<String>, total: u32, beads: &[BeadRow], ctx: &Ctx) {
    let ready = ctx.is(&["ready"]);
    if total == 0 {
        if ready {
            out.plain(0, "beads", "0 beads are ready to be worked on");
            hints.push(ctx.run("list --state open", "to see what is open and why it waits"));
        } else {
            out.plain(0, "beads", "0 beads match");
        }
        return;
    }
    let more = commands::fields(ctx.parsed, commands::LIST_FIELDS).unwrap_or_default();
    let mut fields = vec!["id", "kind", "state", "title"];
    for field in &more {
        match *field {
            commands::STEERING => fields.extend(commands::STEERING_COLUMNS),
            one => fields.push(one),
        }
    }
    let rows: Vec<Vec<Cell>> = beads
        .iter()
        .map(|bead| {
            let mut row = vec![
                Cell::text(&bead.id),
                Cell::text(bead.kind),
                Cell::text(bead.state),
                Cell::text(&bead.title),
            ];
            for field in &more {
                if *field == commands::STEERING {
                    row.extend(steering_cells(bead.steering.as_ref()));
                    continue;
                }
                row.push(match *field {
                    "parent" => Cell::maybe(bead.parent.as_ref()),
                    "labels" => joined(&bead.labels),
                    "dependencies" => joined(&bead.dependencies),
                    "assigned" => Cell::maybe(bead.assigned.as_ref()),
                    commands::WORK => {
                        Cell::maybe(maykr_view::work::group(bead).map(|group| group.title()))
                    }
                    _ => Cell::maybe(bead.owner.as_ref()),
                });
            }
            row
        })
        .collect();
    out.plain(0, "count", format!("{} of {total} total", beads.len()));
    out.table(0, "beads", &fields, &rows);
    if beads.len() < total as usize {
        let all = format!("{} --limit {total}", ctx.command.name());
        hints.push(ctx.run(&all, &format!("for all {total}")));
    }
    hints.push(ctx.run("show <id>", "for one bead"));
    if ready {
        hints.push(ctx.run(
            "steering explain <id>",
            "to see why a bead does or does not run",
        ));
    }
}

fn waits(
    out: &mut Toon,
    hints: &mut Vec<String>,
    (total, waits): (u32, &[WaitView]),
    unknown: &[ArenaName],
    ctx: &Ctx,
) {
    let row = |wait: &WaitView| {
        let who = wait
            .who
            .as_ref()
            .map_or("nobody".to_owned(), ToString::to_string);
        let next = match ctx.project {
            Some(project) => format!("{} --project {project}", wait.next),
            None => wait.next.clone(),
        };
        vec![
            Cell::text(&wait.bead),
            Cell::text(who),
            Cell::text(&wait.on),
            Cell::text(span(wait.age_ms)),
            Cell::text(clip(&wait.why, ROW_CLIP, false).0),
            Cell::text(next),
        ]
    };
    if total > 0 {
        let rows: Vec<Vec<Cell>> = waits.iter().map(row).collect();
        let fields = ["bead", "who", "for", "since", "why", "next"];
        out.plain(0, "count", format!("{} of {total} total", rows.len()));
        out.table(0, "waits", &fields, &rows);
    } else if unknown.is_empty() {
        out.plain(0, "waits", "0 waits, nothing stands still");
    } else {
        out.plain(0, "waits", "0 waits known");
    }
    if waits.len() < total as usize {
        let all = format!("waits --limit {total}");
        hints.push(ctx.run(&all, &format!("for all {total}")));
    }
    if !unknown.is_empty() {
        out.list(0, "unknown", unknown);
        hints.push(
            "An Arena under `unknown` could not be asked: what its sessions do is not known"
                .to_owned(),
        );
    }
}

fn history(out: &mut Toon, hints: &mut Vec<String>, total: u32, entries: &[EntryView], ctx: &Ctx) {
    if total == 0 {
        out.plain(0, "history", "0 changes match");
        return;
    }
    let mut cut = false;
    let rows: Vec<Vec<Cell>> = entries
        .iter()
        .map(|entry| {
            let change = &entry.change;
            let what = serde_json::to_value(&change.what);
            let (what, clipped) = clipped_words(what, ctx.full());
            cut |= clipped;
            let text = entry.text.as_deref().unwrap_or_default();
            let (text, clipped) = clip(text, ROW_CLIP, ctx.full());
            cut |= clipped;
            vec![
                Cell::text(at(change.at)),
                Cell::text(&entry.project),
                Cell::bare(change.seq),
                Cell::text(&change.bead),
                Cell::text(&change.actor),
                Cell::text(what),
                Cell::text(text),
            ]
        })
        .collect();
    out.plain(0, "count", format!("{} of {total} total", entries.len()));
    let fields = ["at", "project", "seq", "bead", "actor", "what", "text"];
    out.table(0, "history", &fields, &rows);
    // The same question again, with another limit or with whole texts.
    let again = |limit: Option<&str>, full: bool| {
        let mut line = ctx.command.name();
        let asked = |flag| (flag, ctx.parsed.opt(flag));
        let flags = [
            asked("bead"),
            asked("who"),
            asked("since"),
            ("limit", limit),
        ];
        for (flag, value) in flags {
            if let Some(value) = value {
                line.push_str(&format!(" --{flag} {value}"));
            }
        }
        if full {
            line.push_str(" --full");
        }
        line
    };
    if entries.len() < total as usize {
        let all = again(Some(&total.to_string()), ctx.full());
        hints.push(ctx.run(&all, &format!("for all {total}")));
    }
    if cut {
        let whole = again(ctx.parsed.opt("limit"), true);
        hints.push(ctx.run(&whole, "for the complete texts"));
    }
}

fn briefing(out: &mut Toon, hints: &mut Vec<String>, card: &BriefingView, ctx: &Ctx) {
    let Some(text) = &card.text else {
        let none = format!("no status card is written for {}", card.project);
        out.plain(0, "briefing", none);
        if let Some(tracker) = &card.tracker {
            let write = format!("update {tracker} --set briefing=\"<text>\"");
            hints.push(ctx.run(&write, "to write it"));
        }
        return;
    };
    out.open(0, "briefing");
    out.text(1, "project", &card.project);
    out.maybe(1, "updated", card.updated.map(at));
    out.maybe(1, "age", card.age_ms.map(span));
    let (text, cut) = clip(text, CLIP * 3, ctx.full());
    out.text(1, "text", text);
    if cut {
        hints.push(ctx.run("briefing --full", "for the complete card"));
    }
}

fn worktree(out: &mut Toon, hints: &mut Vec<String>, held: &WorktreeView, ctx: &Ctx) {
    out.text(0, "worktree", &held.seat)
        .text(0, "arena", &held.arena);
    out.text(0, "path", &held.path).text(0, "head", &held.head);
    let commits = held.commits.iter();
    let commits: Vec<Vec<Cell>> = commits
        .map(|commit| vec![Cell::text(&commit.id), Cell::text(&commit.subject)])
        .collect();
    if commits.is_empty() {
        out.plain(0, "unpublished", "0 commits");
    } else {
        out.table(0, "unpublished", &["commit", "subject"], &commits);
    }
    if held.changes.is_empty() {
        out.plain(0, "uncommitted", "0 files");
    } else {
        out.list(0, "uncommitted", &held.changes);
    }
    out.text(0, "token", &held.token);
    let discard = format!("worktree discard {} {}", held.seat, held.token);
    hints.push(slayer_only(
        &ctx.run(&discard, "to remove it and lose all of the above"),
    ));
}

fn preview(out: &mut Toon, hints: &mut Vec<String>, preview: &PreviewView, ctx: &Ctx) {
    out.open(0, "preview");
    out.plain(1, "action", preview.action);
    out.text(1, "bead", &preview.bead);
    if preview.narrow {
        out.plain(1, "narrow", "true (this bead alone, not what lies below)");
    }
    let total = preview.affected.len();
    out.plain(
        1,
        "changes",
        format!("{} of {total} beads", preview.changed),
    );
    out.text(1, "token", &preview.token);
    let rows: Vec<Vec<Cell>> = preview
        .affected
        .iter()
        .map(|row| {
            let hold = row.after.hold.as_ref();
            vec![
                Cell::text(&row.bead),
                Cell::text(&row.title),
                Cell::maybe(row.owner.as_ref()),
                Cell::text(&row.after.go),
                Cell::maybe(hold.map(|from| format!("hold from {from}"))),
                Cell::bare(row.changes),
            ]
        })
        .collect();
    let fields = [
        "bead",
        "title",
        "owner",
        "go_after",
        "hold_after",
        "changes",
    ];
    out.table(0, "affected", &fields, &rows);
    out.plain(0, "written", "nothing yet");
    let apply = format!("apply {}", preview.token);
    hints.push(slayer_only(
        &ctx.run(&apply, "to do it, unless the beads changed since"),
    ));
}

fn rules(out: &mut Toon, hints: &mut Vec<String>, rules: &RulesView, ctx: &Ctx) {
    out.open(0, "change");
    out.plain(1, "seq", rules.change.seq);
    out.text(1, "bead", &rules.change.bead);
    out.text(1, "actor", &rules.change.actor);
    out.text(1, "at", at(rules.change.at));
    out.text(1, "what", words(serde_json::to_value(&rules.change.what)));
    out.open(0, "bead_now");
    out.plain(1, "go", rules.go).plain(1, "hold", rules.hold);
    out.plain(1, "ready", rules.ready);
    if !rules.core.is_empty() {
        let core = rules.core.iter();
        let core: Vec<String> = core.map(|core| words(serde_json::to_value(core))).collect();
        out.list(0, "core", &core);
    }
    let fired = format!("{} of {} rules", rules.fired, rules.rules.len());
    out.plain(0, "fired", fired);
    // A rule for another kind of change says nothing about this one.
    let elsewhere = WhyNot::OtherChange.to_string();
    let concerned = |rule: &&RuleView| ctx.full() || rule.why.as_deref() != Some(&elsewhere);
    let shown: Vec<&RuleView> = rules.rules.iter().filter(concerned).collect();
    let rows: Vec<Vec<Cell>> = shown
        .iter()
        .map(|rule| {
            let reaction = rule.reaction.as_ref();
            let reaction = reaction.map(|reaction| words(serde_json::to_value(reaction)));
            vec![
                Cell::text(&rule.rule),
                Cell::text(&rule.outcome),
                Cell::maybe(reaction),
                Cell::maybe(rule.why.as_ref()),
            ]
        })
        .collect();
    if shown.is_empty() {
        out.plain(0, "rules", "0 rules react to a change of this kind");
    } else {
        out.table(0, "rules", &["rule", "outcome", "reaction", "why"], &rows);
    }
    let left_out = rules.rules.len() - shown.len();
    if left_out > 0 {
        let all = format!("rule explain {} --full", rules.change.seq);
        let why = format!("for the {left_out} rules that react to another kind of change");
        hints.push(ctx.run(&all, &why));
    }
}

/// What to do about a refusal.
pub fn advice(error: &ApiError, ctx: Option<&Ctx>) -> Vec<String> {
    let run = |command: &str, why: &str| match ctx {
        Some(ctx) => ctx.run(command, why),
        None => format!("Run `maykr {command}` {why}"),
    };
    let by_hand = ctx.is_some_and(|ctx| ctx.by_hand);
    match error.code {
        // In a terminal a seat was taken in, the login is not the way on.
        ErrorCode::UnknownToken | ErrorCode::DeadToken if by_hand => {
            let mut ways = vec![
                "The seat that was taken by hand in this terminal is not held by it any more"
                    .to_owned(),
            ];
            ways.extend(seat::ways_on(run));
            ways
        }
        ErrorCode::NotSlayer if by_hand => vec![
            "This terminal holds a seat taken by hand: its commands are the seat's, and only the Slayer does this".to_owned(),
            run("seat leave", "first, or ask from another terminal"),
        ],
        ErrorCode::InUse if ctx.is_some_and(|ctx| ctx.is(&seat::TAKE) || ctx.is(&opening::OPEN)) => vec![
            "A session of the daemon gives the seat back once it has reported and its program is gone: ask again then".to_owned(),
            run("seat leave <seat>", "to give back a seat that another terminal holds, or to end a session the daemon opened for it"),
        ],
        ErrorCode::NoSeat if ctx.is_some_and(|ctx| ctx.is(&opening::OPEN)) => {
            vec![run("open", "to see the roles you can open")]
        }
        ErrorCode::NoHarness if ctx.is_some_and(|ctx| ctx.is(&onboarding::OPEN)) => vec![
            "Leave `--apply` out to see which harnesses may run an onboarding session there"
                .to_owned(),
        ],
        ErrorCode::NoHarness => vec![run("open", "to see which harnesses may run each role")],
        ErrorCode::InUse if ctx.is_some_and(|ctx| ctx.is(&onboarding::OPEN)) => {
            vec![run("session list", "to see the onboarding sessions that are open")]
        }
        ErrorCode::NoCheckout => vec![
            "Name the directory of a git checkout on the Arena, by its whole path or with `~` \
             for the home there"
                .to_owned(),
        ],
        ErrorCode::NoTerminal => vec![
            "A seat is taken from inside the session that fills it: have the agent you started in a terminal of the mux run `maykr seat take`".to_owned(),
        ],
        ErrorCode::NoToken => vec![
            "A session finds its token in the file MAYKR_TOKEN_FILE names, set by the daemon at its start".to_owned(),
            run("login", "to prove to be the Slayer; the login is kept on this device"),
        ],
        ErrorCode::UnknownToken | ErrorCode::DeadToken => vec![
            "A session whose token is dead has ended: stop working".to_owned(),
            run("login", "if you are the Slayer and the login of this device was given back"),
        ],
        ErrorCode::NotSlayer => {
            vec!["Only the Slayer does this: ask with `maykr ask <bead> \"<question>\"`".to_owned()]
        }
        ErrorCode::NotASeat => vec!["Only a session in its seat does this".to_owned()],
        ErrorCode::BadProof => vec![run("login", "for a new challenge, and sign that one")],
        ErrorCode::ProjectRequired => {
            vec!["Name the Project: add `--project <key>` or set MAYKR_PROJECT".to_owned()]
        }
        ErrorCode::NoProject => vec![run("project list", "to see the Projects")],
        ErrorCode::NotFound => vec![run("list", "to see the beads there are")],
        ErrorCode::Closed => vec![run("show <bead>", "to see what came of it")],
        ErrorCode::Reserved => vec![
            "Steering goes through `maykr go|hold|clear go|clear hold <bead>` and `maykr apply`"
                .to_owned(),
            "An answer goes through `maykr answer`, the Inbox through `maykr notify` and `maykr dismiss`"
                .to_owned(),
        ],
        ErrorCode::Stale => {
            vec!["Preview again (`maykr go|hold|clear go|clear hold <bead>`) and apply the new token".to_owned()]
        }
        ErrorCode::Held => vec![run("steering explain <bead>", "to see where the hold comes from")],
        ErrorCode::NoSession => vec![run("brief", "first: the brief is the receipt of the summon")],
        ErrorCode::NoSuchSession => vec![run("session list", "to see the sessions there are")],
        ErrorCode::OpenChildren => vec![run("list --parent <bead> --state open", "to see what is open below")],
        ErrorCode::NoGreenVerdict => vec![run("show <bead>", "to see what the gate said")],
        ErrorCode::NoMail => vec![run("inbox", "to see the mail of the seat")],
        ErrorCode::NoOption | ErrorCode::NotADecision | ErrorCode::Answered => {
            vec![run("inbox", "to see the decisions and their options")]
        }
        ErrorCode::NotAsked => vec![run(
            "list --kind decision --state open",
            "to see the open questions",
        )],
        ErrorCode::NoTool => vec![run("tool list", "to see the tools and the Arenas they are on")],
        ErrorCode::NoChange => vec![run("changes", "to see the changes and their numbers")],
        ErrorCode::NotLanded => vec![
            run("waits", "to see what it waits for"),
            run("land <bead>", "again when that is gone: nothing lands twice. When the main line moved the gate runs again by itself. The coordinating role is woken when the daemon says anew that the head may land, and not when only git failed here. Never push to the main line yourself"),
        ],
        ErrorCode::NoCredential => vec![
            "A session writes to the repository of its Project and to no other: check the address of the remote".to_owned(),
        ],
        ErrorCode::NoSecret => vec![run(
            "secret list",
            "to see the secrets, who each is for and whether it has a value",
        )],
        // Some of them may be there: `Unavailable` says nothing of that.
        ErrorCode::Unavailable if ctx.is_some_and(Ctx::exports) => vec![
            "The same command may be run again, no bead comes twice. When the store does not take \
             a bead, correct it in the old store, or make a file without it and name that"
                .to_owned(),
        ],
        ErrorCode::Unavailable if ctx.is_some_and(Ctx::adopts) => vec![
            "The same command may be run again, no bead comes twice. When the store does not take \
             a bead, take its line out of the file first"
                .to_owned(),
        ],
        ErrorCode::Unavailable => {
            vec!["Nothing is known and nothing was assumed: try again in a moment".to_owned()]
        }
        _ => Vec::new(),
    }
}

// The keys of the tools a Session calls.

fn secrets(out: &mut Toon, hints: &mut Vec<String>, secrets: &[SecretView]) {
    if secrets.is_empty() {
        out.plain(0, "secrets", "0 secrets, none is declared");
        hints.push(
            "The Slayer declares one in `secrets.toml` in the configuration of the daemon"
                .to_owned(),
        );
        return;
    }
    let row = |secret: &SecretView| {
        let purposes: Vec<_> = secret.purposes.iter().collect();
        let arenas: Vec<_> = secret.arenas.iter().collect();
        vec![
            Cell::text(&secret.name),
            Cell::text(&secret.env),
            joined(&purposes),
            if arenas.is_empty() {
                Cell::text("the Slayer alone")
            } else {
                joined(&arenas)
            },
            Cell::maybe(secret.set.map(at)),
            Cell::bare(secret.state.as_str()),
        ]
    };
    let rows: Vec<Vec<Cell>> = secrets.iter().map(row).collect();
    let fields = ["name", "env", "for", "arenas", "set", "state"];
    out.table(0, "secrets", &fields, &rows);
    if secrets.iter().any(|s| s.state == SecretState::NoValue) {
        hints.push(
            "The Slayer sets a value: `<password manager> | maykr secret set <name>`".to_owned(),
        );
    }
    hints.push(
        "Run `maykr secret run --for <for> -- <command>` to start a command with the secrets for it"
            .to_owned(),
    );
}

// The tools the adapters drive.

fn tools(out: &mut Toon, hints: &mut Vec<String>, tools: &[maykr_api::ToolView]) {
    if tools.is_empty() {
        out.plain(0, "tools", "0 tools, this daemon manages none");
        return;
    }
    let row = |tool: &maykr_api::ToolView| {
        vec![
            Cell::text(&tool.name),
            Cell::text(&tool.arena),
            Cell::maybe(tool.in_use.as_ref()),
            Cell::maybe(tool.available.as_ref()),
            Cell::bare(&tool.state),
        ]
    };
    let rows: Vec<Vec<Cell>> = tools.iter().map(row).collect();
    let fields = ["name", "arena", "in_use", "available", "state"];
    out.table(0, "tools", &fields, &rows);
    let problem = |tool: &maykr_api::ToolView| {
        let problem = tool.problem.as_ref()?;
        Some(vec![
            Cell::text(&tool.name),
            Cell::text(&tool.arena),
            Cell::text(problem),
        ])
    };
    let problems: Vec<Vec<Cell>> = tools.iter().filter_map(problem).collect();
    if !problems.is_empty() {
        out.table(0, "problems", &["name", "arena", "problem"], &problems);
    }
    if let Some(tool) = tools.iter().find(|tool| tool.state != "up_to_date") {
        let name = &tool.name;
        hints.push(slayer_only(&format!(
            "Run `maykr tool upgrade {name}` to install, check and take into use what is available"
        )));
    }
    let name = &tools[0].name;
    hints.push(slayer_only(&format!(
        "Run `maykr tool check {name}` to run the check of the version in use"
    )));
}

/// The cases that failed, per Arena.
fn failed_cases<'a>(
    out: &mut Toon,
    failed: impl Iterator<Item = (&'a maykr_core::ArenaName, &'a maykr_api::CheckCaseView)>,
) {
    let row = |(arena, case): (&maykr_core::ArenaName, &maykr_api::CheckCaseView)| {
        let failure = case.failure.as_ref()?;
        Some(vec![
            Cell::text(arena),
            Cell::text(&case.name),
            Cell::text(failure),
        ])
    };
    let rows: Vec<Vec<Cell>> = failed.filter_map(row).collect();
    if !rows.is_empty() {
        out.table(0, "failed", &["arena", "case", "failure"], &rows);
    }
}

fn tool_checks(
    out: &mut Toon,
    hints: &mut Vec<String>,
    checks: &[maykr_api::ToolCheckView],
    ctx: &Ctx,
) {
    let row = |check: &maykr_api::ToolCheckView| {
        let failed = check.cases.iter().filter(|case| case.failure.is_some());
        vec![
            Cell::text(&check.name),
            Cell::text(&check.arena),
            Cell::maybe(check.version.as_ref()),
            Cell::bare(check.passed),
            Cell::bare(check.cases.len()),
            Cell::bare(failed.count()),
        ]
    };
    let rows: Vec<Vec<Cell>> = checks.iter().map(row).collect();
    let fields = ["name", "arena", "version", "passed", "cases", "failed"];
    out.table(0, "checks", &fields, &rows);
    let failed = checks
        .iter()
        .flat_map(|check| check.cases.iter().map(move |case| (&check.arena, case)));
    failed_cases(out, failed);
    let problem = |check: &maykr_api::ToolCheckView| {
        let problem = check.problem.as_ref()?;
        Some(vec![Cell::text(&check.arena), Cell::text(problem)])
    };
    let problems: Vec<Vec<Cell>> = checks.iter().filter_map(problem).collect();
    if !problems.is_empty() {
        out.table(0, "problems", &["arena", "problem"], &problems);
    }
    if checks.iter().any(|check| !check.passed) {
        hints.push(
            "A version that does not pass is not one to work with: no session should start on it"
                .to_owned(),
        );
        hints.push(ctx.run(
            "tool list",
            "to see what is in use and what could be installed",
        ));
    }
}

fn tool_upgrades(
    out: &mut Toon,
    hints: &mut Vec<String>,
    upgrades: &[maykr_api::ToolUpgradeView],
    ctx: &Ctx,
) {
    let row = |done: &maykr_api::ToolUpgradeView| {
        vec![
            Cell::text(&done.name),
            Cell::text(&done.arena),
            Cell::bare(&done.outcome),
            Cell::maybe(done.from.as_ref()),
            Cell::maybe(done.to.as_ref()),
            Cell::maybe(done.backup.as_ref()),
        ]
    };
    let rows: Vec<Vec<Cell>> = upgrades.iter().map(row).collect();
    let fields = ["name", "arena", "outcome", "from", "to", "backup"];
    out.table(0, "upgrades", &fields, &rows);
    let failed = upgrades
        .iter()
        .flat_map(|done| done.failed.iter().map(move |case| (&done.arena, case)));
    failed_cases(out, failed);
    let mut sessions: Vec<Vec<Cell>> = Vec::new();
    for running in upgrades.iter().flat_map(|done| &done.sessions) {
        let row = vec![Cell::text(&running.arena), Cell::text(&running.session)];
        if !sessions.contains(&row) {
            sessions.push(row);
        }
    }
    if !sessions.is_empty() {
        out.table(0, "sessions", &["arena", "session"], &sessions);
    }
    let reason = |done: &maykr_api::ToolUpgradeView| {
        let reason = done.reason.as_ref()?;
        Some(vec![Cell::text(&done.arena), Cell::text(reason)])
    };
    let reasons: Vec<Vec<Cell>> = upgrades.iter().filter_map(reason).collect();
    if !reasons.is_empty() {
        out.table(0, "reasons", &["arena", "reason"], &reasons);
    }
    let outcome = |word: &str| upgrades.iter().any(|done| done.outcome == word);
    if outcome("sessions_running") {
        hints.push(
            "Nothing was changed: no tool is changed while a session runs. Run it again when they have ended"
                .to_owned(),
        );
    }
    if outcome("sessions_unknown") {
        hints.push(
            "Nothing was changed: an Arena could not be asked, and a session may run there"
                .to_owned(),
        );
    }
    if outcome("check_failed") {
        hints.push(
            "The version that failed lies on disk and is not in use; the one before still is"
                .to_owned(),
        );
    }
    if outcome("needs_human") {
        let name = &upgrades[0].name;
        hints.push(ctx.run(
            &format!("tool upgrade {name}"),
            "again once that is done: it is checked before it is used",
        ));
    }
    if outcome("upgraded") {
        hints.push("The version before stays on disk to go back to".to_owned());
    }
}
