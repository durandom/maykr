//! `maykr onboard open <path>` and `maykr onboard close <key>`: the
//! onboarding session of a repository, from the shell. The box "New
//! Project" of `maykr-hud` asks the daemon the same.
//!
//! Without `--apply` it is a preview: the daemon looks at the path, what
//! was chosen is laid over what it proposes, and nothing opens. What is
//! wrong is said there, in the daemon's words where it has them. With
//! `--apply` the session is opened, or the Slayer is brought to the one
//! that is open for the checkout.
//!
//! Who may do this is for the daemon to say, as for every command: a
//! session is refused there, before anything is looked at.

use maykr_api::{OnboardAsk, OnboardLookView, OnboardOpenedView, Verb, secret_in};
use maykr_core::ProjectKey;
use maykr_core::checkout::Remote;
use maykr_core::onboarding::ONBOARD;

use crate::adopt::shell;
use crate::args::Parsed;
use crate::opening::{on_or_off, shown, yolo};
use crate::render::Ctx;
use crate::toon::{Cell, Toon};

/// The words that open an onboarding session.
pub const OPEN: [&str; 2] = ["onboard", "open"];

/// The words that end one.
pub const CLOSE: [&str; 2] = ["onboard", "close"];

/// The flag that leaves the beads of an old store where they are.
const NO_OLD_BEADS: &str = "no-old-beads";

/// The flags a choice is made with, in the order a command line is shown.
const CHOICES: [&str; 6] = ["arena", "key", "remote", "base", "harness", "yolo"];

/// What the Slayer chose on the command line.
fn ask(parsed: &Parsed) -> Result<OnboardAsk, String> {
    Ok(OnboardAsk {
        path: parsed.arg(0).to_owned(),
        arena: parsed.typed_opt("arena")?,
        key: parsed.typed_opt("key")?,
        remote: parsed.opt("remote").map(str::to_owned),
        base: parsed.opt("base").map(str::to_owned),
        // Where the checkout has an old store its beads come along,
        // unless the Slayer says no.
        old_beads: parsed.has(NO_OLD_BEADS).then_some(false),
        harness: parsed.opt("harness").map(str::to_owned),
        yolo: yolo(parsed)?,
        // Added in `run`: it comes from the environment.
        asked_from: None,
    })
}

/// The request of `maykr onboard open`: a look, or with `--apply` the
/// opening.
pub fn open(parsed: &Parsed) -> Result<Verb, String> {
    let ask = ask(parsed)?;
    if parsed.has("apply") {
        return Ok(Verb::OnboardOpen { ask });
    }
    Ok(Verb::OnboardLook {
        path: ask.path,
        arena: ask.arena,
        key: ask.key,
    })
}

/// The tab a person finds the session in.
fn tab(key: &ProjectKey, arena: impl std::fmt::Display) -> String {
    format!("the tab `{ONBOARD}` in the session `{key}` of the mux on {arena}")
}

/// The command line that opens what the preview shows: the checkout by its
/// whole path, and every choice as it was made.
fn command(view: &OnboardLookView, parsed: &Parsed) -> String {
    let top = view.checkout.top.as_ref();
    let path = top.map_or_else(|| parsed.arg(0).to_owned(), |top| top.display().to_string());
    let mut words = vec!["maykr onboard open".to_owned(), shell(&path)];
    for flag in CHOICES {
        if let Some(value) = parsed.opt(flag) {
            words.push(format!("--{flag} {}", shell(value)));
        }
    }
    if parsed.has(NO_OLD_BEADS) {
        words.push(format!("--{NO_OLD_BEADS}"));
    }
    words.push("--apply".to_owned());
    words.join(" ")
}

/// What would be opened: what the look proposes, with what was chosen
/// laid over it.
struct Preview<'a> {
    view: &'a OnboardLookView,
    remote: Option<&'a Remote>,
    base: &'a str,
    old_beads: bool,
    harness: &'a str,
    yolo: bool,
    problems: Vec<String>,
}

impl<'a> Preview<'a> {
    fn new(view: &'a OnboardLookView, parsed: &'a Parsed) -> Self {
        let mut problems = Vec::new();
        problems.extend(view.refused.clone());
        // A session that is open for the checkout is gone to, under the
        // key it has.
        if view.open.is_none() {
            problems.extend(view.key_problem.clone());
        }
        let remotes = &view.checkout.remotes;
        let named = parsed.opt("remote").or(view.remote.as_deref());
        let is = |remote: &&Remote| named.is_some_and(|n| remote.name == n || remote.url == n);
        let remote = remotes.iter().find(is);
        if let (None, Some(named), false) = (remote, parsed.opt("remote"), remotes.is_empty()) {
            let names: Vec<&str> = remotes.iter().map(|remote| remote.name.as_str()).collect();
            problems.push(format!(
                "the checkout has no remote {named}: it has {}",
                names.join(", ")
            ));
        }
        problems.extend(remote.and_then(secret_in));
        let harness = parsed.opt("harness").unwrap_or(&view.harness);
        if !view.harnesses.iter().any(|name| name == harness) {
            problems.push(match &view.harnesses[..] {
                [] => format!("the harness {harness} may not run it there, and no other may"),
                others => format!(
                    "the harness {harness} may not run it there: one of {} may",
                    others.join(", ")
                ),
            });
        }
        let old_beads = view.checkout.old.is_some() && !parsed.has(NO_OLD_BEADS);
        Self {
            view,
            remote,
            base: parsed.opt("base").unwrap_or(&view.base),
            old_beads,
            harness,
            // A word that is neither was refused before the daemon was
            // asked.
            yolo: yolo(parsed).ok().flatten().unwrap_or(view.yolo),
            problems,
        }
    }

    fn old_beads(&self) -> String {
        match &self.view.checkout.old {
            None => "none: the checkout has no old store".to_owned(),
            Some(old) if self.old_beads => {
                format!(
                    "yes, from the old store in {}{}",
                    old.dir.display(),
                    old.says()
                )
            }
            Some(old) => format!("no: the old store in {} stays as it is", old.dir.display()),
        }
    }

    fn help(&self, parsed: &Parsed) -> Vec<String> {
        let run = command(self.view, parsed);
        if let Some(key) = &self.view.open {
            return vec![format!(
                "An onboarding session is open for this checkout, as {key}. Run `{run}` to go to it"
            )];
        }
        if !self.problems.is_empty() {
            return vec![
                "Nothing opens as it is: change what the problems name, and look again".to_owned(),
                format!(
                    "Choose with --key <key>, --remote <name>, --base <branch>, --harness <name>, \
                     --yolo on|off, --{NO_OLD_BEADS}"
                ),
            ];
        }
        let mut help = vec![
            format!("Show this to the Slayer. On their yes run `{run}`"),
            format!(
                "Choose otherwise with --key <key>, --remote <name>, --base <branch>, --harness \
                 <name>, --yolo on|off, --{NO_OLD_BEADS}"
            ),
        ];
        if let Some(key) = &self.view.key {
            help.push(format!(
                "The session opens as {}, and follows `maykr guide onboard`",
                tab(key, &self.view.arena)
            ));
        }
        help
    }
}

/// The preview of `maykr onboard open`.
pub fn preview(view: &OnboardLookView, parsed: &Parsed, json: bool) -> String {
    let preview = Preview::new(view, parsed);
    let help = preview.help(parsed);
    let checkout = &view.checkout;
    let top = checkout.top.as_ref().map(|top| top.display().to_string());
    if json {
        let mut line = serde_json::json!({
            "type": "onboarding_preview",
            "arena": view.arena,
            "checkout": top,
            "layout": checkout.layout,
            "key": view.key,
            "remote": preview.remote.map(|remote| &remote.name),
            "address": preview.remote.map(|remote| &remote.url),
            "remotes": checkout.remotes,
            "base": preview.base,
            "old_beads": preview.old_beads,
            "old_store": checkout.old,
            "harness": preview.harness,
            "harnesses": view.harnesses,
            "yolo": preview.yolo,
            "open": view.open,
            "help": help,
        });
        if !preview.problems.is_empty() {
            line["problems"] = serde_json::json!(preview.problems);
        }
        return format!("{line}\n");
    }
    let mut out = Toon::new();
    out.text(0, "onboarding", "preview: nothing was opened");
    out.text(0, "arena", &view.arena);
    out.maybe(0, "checkout", top);
    out.text(0, "layout", checkout.layout.says());
    out.maybe(0, "key", view.key.as_ref());
    if let Some(remote) = preview.remote {
        out.text(0, "remote", &remote.name);
        out.text(0, "address", &remote.url);
    }
    if checkout.remotes.len() > 1 {
        let row = |remote: &Remote| vec![Cell::text(&remote.name), Cell::text(&remote.url)];
        let rows: Vec<Vec<Cell>> = checkout.remotes.iter().map(row).collect();
        out.table(0, "remotes", &["name", "address"], &rows);
    }
    out.text(0, "base", preview.base);
    out.text(0, "old_beads", preview.old_beads());
    out.text(0, "harness", preview.harness);
    if view.harnesses.len() > 1 {
        out.text(0, "harnesses", view.harnesses.join("|"));
    }
    out.plain(0, "yolo", on_or_off(preview.yolo));
    if let Some(key) = &view.open {
        out.text(0, "open", key);
    }
    if !preview.problems.is_empty() {
        out.list(0, "problems", &preview.problems);
    }
    out.help(&help);
    out.finish()
}

/// An onboarding session the Slayer can talk to: opened just now, or open
/// before.
pub fn opened(out: &mut Toon, hints: &mut Vec<String>, opened: &OnboardOpenedView, ctx: &Ctx) {
    let OnboardOpenedView {
        key,
        summon,
        arena,
        path,
        started,
        shown: view,
    } = opened;
    let now = if started.is_some() {
        "is open"
    } else {
        "was open already"
    };
    let says = format!("the onboarding session of {key} {now} · {}", shown(view));
    out.text(0, "result", says)
        .text(0, "key", key)
        .text(0, "arena", arena)
        .text(0, "session", summon)
        .text(0, "checkout", path);
    match started {
        Some(choice) => {
            out.plain(0, "opened", "true");
            out.text(0, "harness", &choice.harness);
            out.plain(0, "yolo", on_or_off(choice.yolo));
        }
        None => {
            let chose = CHOICES.iter().any(|flag| ctx.parsed.has(flag));
            let chose = chose || ctx.parsed.has(NO_OLD_BEADS);
            let for_nothing = if chose {
                ", and what you chose now counted for nothing"
            } else {
                ""
            };
            let why = format!("false (no-op: one was open already{for_nothing})");
            out.text(0, "opened", why);
        }
    }
    let tab = tab(key, arena);
    hints.push(format!("It is {tab}"));
    hints.push(
        "The Project comes to be when the session runs `maykr onboard --apply` on your yes: \
         nothing is there before"
            .to_owned(),
    );
    hints.push(format!(
        "Run `maykr onboard close {key}` to end it; it ends too when you quit its program"
    ));
}

/// What became of the onboarding session of a key.
pub fn closed(out: &mut Toon, hints: &mut Vec<String>, key: &ProjectKey, open: bool, hidden: bool) {
    let says = match (open, hidden) {
        (false, _) => format!("no onboarding session of {key} was open"),
        (true, false) => {
            format!("the onboarding session of {key} has ended, and nothing of it is kept")
        }
        (true, true) => format!(
            "the onboarding session of {key} is not listed by its mux, and nobody stopped it"
        ),
    };
    out.text(0, "result", says).text(0, "key", key);
    match (open, hidden) {
        (false, _) => out.text(0, "closed", "false (no-op: none was open)"),
        (true, false) => out.plain(0, "closed", "true"),
        (true, true) => out.text(0, "closed", "false (its tab may have been closed by hand)"),
    };
    if open && hidden {
        hints.push(
            "A tab that was closed by hand may come back for a while. The daemon lets go of the \
             session when that time is over; run the same command again then"
                .to_owned(),
        );
    }
}
