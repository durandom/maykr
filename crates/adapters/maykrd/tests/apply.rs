//! `maykrd drift` and `maykrd apply`, and what `maykrd check` says about the
//! instruction files.
//!
//! Every home here is a throwaway directory. The settings in it are made
//! like those of a host on which other programs write too, with values that
//! were made up for this. The program itself is run with an environment of
//! its own, so it never comes near the home of whoever runs the tests.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use maykr_daemon::Home;
use maykr_daemon::profiles::unseen;
use maykrd::apply::{Done, apply};
use maykrd::check::{Finding, Report, Status, check};
use maykrd::drift::{Drifts, Kind, Row, drift};
use maykrd::init::init;
use serde_json::{Value as Json, json};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// It stands in every text and in every value of a host that is not ours.
/// No output may have it.
const SECRET: &str = "NOT-A-REAL-LOGIN";

/// The two sources of most tests. Nothing may be added to them, so they end
/// in ways of their own.
const COMMON: &str = "Write English.\nBe brief.\n\n";
const OWN: &str = "Say who wrote a commit.";

const SETTINGS: &str = "user/.claude/settings.json";
const CLAUDE: &str = "user/.claude/CLAUDE.md";
const CODEX: &str = "user/.codex/AGENTS.md";
const PI: &str = "user/.pi/agent/AGENTS.md";

/// All of them, in the order of their names.
const FILES: [&str; 4] = [CLAUDE, SETTINGS, CODEX, PI];

/// A throwaway directory with a home of the daemon (`config`, `state`) and
/// the home of a host's user, removed when the value goes.
struct Site(PathBuf);

impl Drop for Site {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An Arena of `arenas.toml`.
fn arena(name: &str, home: &Path, more: &str) -> String {
    let home = json!(home.display().to_string());
    format!("[[arena]]\nname = \"{name}\"\nhome = {home}\nmux = \"own\"\n{more}\n")
}

impl Site {
    /// One Arena on this host, whose user has all three harnesses and no
    /// file of them yet, and the profile maykr ships.
    fn new() -> Self {
        Self::of("user")
    }

    /// The same, with this name for the home of the user.
    fn of(user: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("maykrd-apply-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let site = Self(fs::canonicalize(dir).unwrap());
        for harness in [".claude", ".codex", ".pi/agent"] {
            fs::create_dir_all(site.path(user).join(harness)).unwrap();
        }
        let here = arena("orchard", &site.path(user), "");
        site.write("config/arenas.toml", &here);
        init(&site.home(), None).unwrap();
        site
    }

    /// The site with both sources and the files of a host that has its own.
    fn with_texts() -> Self {
        let site = Self::new();
        site.write("config/instructions.md", COMMON);
        site.write("config/harness/codex.md", OWN);
        site.write(SETTINGS, &settings().to_string());
        site.write(CLAUDE, &format!("{SECRET} of claude\n"));
        site.write(CODEX, &format!("{SECRET} of codex\n"));
        site
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
    }

    /// Takes the table of the held keys out of the profile, as it was before
    /// there was one, and gives what is left of the file.
    fn without_the_table(&self) -> String {
        let profile = self.read("config/harness/claude.toml");
        let (old, _) = profile.split_once("\n[held]\n").unwrap();
        self.write("config/harness/claude.toml", &format!("{old}\n"));
        format!("{old}\n")
    }

    fn json(&self, name: &str) -> Json {
        serde_json::from_str(&self.read(name)).unwrap()
    }

    fn home(&self) -> Home {
        let var = |name: &str| match name {
            "MAYKR_CONFIG_DIR" => Some(self.path("config").display().to_string()),
            "MAYKR_STATE_DIR" => Some(self.path("state").display().to_string()),
            _ => None,
        };
        Home::from_env(var).unwrap()
    }

    fn drift(&self) -> Drifts {
        drift(&self.home(), None).unwrap()
    }

    fn apply(&self) -> Done {
        apply(&self.home(), None).unwrap()
    }

    /// Every file and link below the site: what it holds, and when it was
    /// written.
    fn files(&self) -> BTreeMap<String, (Vec<u8>, SystemTime)> {
        let mut found = BTreeMap::new();
        let mut open = vec![self.0.clone()];
        while let Some(dir) = open.pop() {
            for entry in fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                let meta = fs::symlink_metadata(&path).unwrap();
                if meta.is_dir() {
                    open.push(path);
                    continue;
                }
                let name = path.strip_prefix(&self.0).unwrap().display().to_string();
                let held = fs::read(&path).unwrap_or_default();
                found.insert(name, (held, meta.modified().unwrap()));
            }
        }
        found
    }

    /// What `maykrd check` says about the instruction files.
    fn checked(&self) -> Vec<Finding> {
        let Report(all) = check(&self.home());
        said(&Report(all.clone()));
        let texts = all.into_iter();
        texts
            .filter(|finding| finding.name.starts_with("instructions "))
            .collect()
    }

    /// Runs the program over this home, and gives its exit code and what it
    /// wrote. It is handed nothing of the environment of the test.
    fn maykrd(&self, args: &[&str], env: &[(&str, &str)]) -> (Option<i32>, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_maykrd"));
        command.env_clear().env("HOME", self.path("nobody"));
        command.env("MAYKR_CONFIG_DIR", self.path("config"));
        command.env("MAYKR_STATE_DIR", self.path("state"));
        command.envs(env.iter().copied());
        let ran = command.args(args).output().unwrap();
        let text = [ran.stdout, ran.stderr].concat();
        (ran.status.code(), said(&String::from_utf8(text).unwrap()))
    }
}

/// The settings of a host's user: keys of vega 1.0, a hook of another
/// program, a login, and what the person set.
fn settings() -> Json {
    json!({
        "apiKeyHelper": SECRET,
        "enabledPlugins": { "mine@home": true, "vega-hooks@vega-local": true },
        "env": { "EDITOR": SECRET },
        "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": SECRET }] }] },
        "model": SECRET,
        "outputStyle": "brief",
        "statusLine": { "type": "command", "command": "another-line" },
        "theme": "light",
    })
}

/// What an answer says. No answer shows a value that is not ours, or any
/// text, that of a source neither. And nothing in it does something to the
/// terminal or hides from whoever reads it.
fn said(answer: &impl Display) -> String {
    let text = answer.to_string();
    for hidden in [SECRET, "Be brief", OWN] {
        assert!(!text.contains(hidden), "{text}");
    }
    let odd = |c: char| c != '\n' && (c.is_control() || unseen(c));
    assert!(!text.contains(odd), "{text:?}");
    text
}

/// The rows of a table: the file below the site, the key, and how it
/// differs.
fn rows(site: &Site, rows: &[Row]) -> Vec<(String, String, &'static str)> {
    let row = |row: &Row| {
        let file = row.file.strip_prefix(&site.0).unwrap();
        (file.display().to_string(), row.key.clone(), row.how)
    };
    rows.iter().map(row).collect()
}

fn expected(rows: &[(&str, &str, &'static str)]) -> Vec<(String, String, &'static str)> {
    let row = |(file, key, how): &(&str, &str, &'static str)| {
        ((*file).to_owned(), (*key).to_owned(), *how)
    };
    rows.iter().map(row).collect()
}

/// The files that were written, as the answer names them, in the order of
/// their names.
fn written(site: &Site, done: &Done) -> Vec<String> {
    let name = |file: &PathBuf| {
        let file = file.strip_prefix(&site.0).unwrap();
        file.display().to_string()
    };
    let mut all: Vec<String> = done.written.iter().map(|(_, _, file)| name(file)).collect();
    all.sort();
    all
}

fn keys(done: &Done) -> Vec<(&str, &'static str)> {
    let keys = done.keys.iter();
    keys.map(|put| (put.key.as_str(), put.how)).collect()
}

/// Whether a file is one of the copies a write leaves.
fn is_copy(name: &str) -> bool {
    name.ends_with(".maykr-bak") || name.ends_with(".before-maykr")
}

/// Runs a command of the output, as the person would.
fn sh(command: &str) {
    let ran = Command::new("/bin/sh").args(["-c", command]).output();
    let ran = ran.unwrap();
    assert!(ran.status.success(), "{command}: {ran:?}");
}

#[test]
fn apply_writes_what_drift_shows_and_a_second_one_nothing() {
    let site = Site::with_texts();
    let before = site.files();

    let shown = site.drift();

    let all = expected(&[
        (SETTINGS, "env.DISABLE_AUTOUPDATER", "missing"),
        (CLAUDE, "instructions", "changed"),
        (CODEX, "instructions", "changed"),
        (PI, "instructions", "missing"),
    ]);
    assert_eq!(rows(&site, &shown.drift), all);
    assert_eq!((shown.left.len(), shown.whole()), (0, true));
    let text = said(&shown);
    assert!(text.contains("`maykrd apply` writes the rows"), "{text}");
    // Of a text its lines are counted, those of the host as well.
    let lines = "CLAUDE.md,instructions,changed,a text of 3 lines,a text of 1 lines\n";
    assert!(text.contains(lines), "{text}");
    assert_eq!(site.files(), before, "a look writes nothing");

    let done = site.apply();

    said(&done);
    assert!(done.whole(), "{done}");
    assert_eq!(written(&site, &done), FILES);
    assert_eq!(keys(&done), [("env.DISABLE_AUTOUPDATER", "set")]);
    // On the disk it is the same: these files, their copies, no other.
    let after = site.files();
    let touched = after
        .iter()
        .filter(|(name, file)| before.get(*name) != Some(file));
    let (copies, touched): (Vec<&str>, Vec<&str>) = touched
        .map(|(name, _)| name.as_str())
        .partition(|name| is_copy(name));
    assert_eq!(touched, FILES);
    assert!(before.keys().all(|name| after.contains_key(name)));
    for copy in copies {
        let file = copy.rsplit_once('.').unwrap().0;
        assert!(FILES.contains(&file), "{copy}");
    }
    // The texts byte for byte, and of the settings one key.
    assert_eq!(
        (site.read(CLAUDE), site.read(CODEX)),
        (COMMON.into(), OWN.into())
    );
    assert_eq!(site.read(PI), COMMON);
    let mut one_key_more = settings();
    one_key_more["env"]["DISABLE_AUTOUPDATER"] = json!("1");
    assert_eq!(site.json(SETTINGS), one_key_more);

    let shown = site.drift();
    assert!(shown.drift.is_empty() && shown.as_declared(), "{shown}");
    let again = site.apply();
    assert!(again.whole() && again.written.is_empty(), "{again}");
    assert!(again.keys.is_empty(), "{again}");
    let text = said(&again);
    assert!(text.contains("nothing was written"), "{text}");
    assert!(!text.contains("maykr-bak"), "no new copy: {text}");
    assert_eq!(site.files(), after, "a second one writes nothing");
}

/// The host is the daemon's alone. An empty table says so, and no table says
/// nothing.
#[test]
fn an_empty_table_of_held_keys_says_that_nobody_else_writes() {
    let site = Site::new();
    let old = site.without_the_table();
    site.write("config/harness/claude.toml", &format!("{old}[held]\n"));

    let shown = site.drift();

    let ours = [
        ("env.DISABLE_AUTOUPDATER", "missing", "\"1\""),
        ("hooks", "missing", "a table of 0"),
        ("statusLine", "missing", "a table of 2"),
        ("theme", "default", "\"dark\""),
    ];
    let named: Vec<(&str, &str, &str)> = (shown.drift.iter())
        .map(|row| (row.key.as_str(), row.how, row.declared.as_str()))
        .collect();
    assert_eq!(named, ours);
    let text = said(&shown);
    assert!(text.contains("held[0]{harness,key,owner}:\n"), "{text}");
    assert!(text.contains("undeclared[0]{arena,file,key}:\n"), "{text}");
    let done = site.apply();
    assert!(done.whole(), "{done}");
    let wrote = ours.map(|(key, how, _)| (key, if how == "default" { how } else { "set" }));
    let mut written = keys(&done);
    written.sort();
    assert_eq!(written, wrote);
}

/// The day nobody holds `hooks` any more, the empty table of the profile
/// goes over that of the host. It is one row, and it is every hook.
#[test]
fn a_row_that_takes_hooks_away_says_how_many_and_so_does_the_write() {
    let site = Site::new();
    let hook = |nth: usize| json!({ "type": "command", "command": format!("{SECRET} {nth}") });
    let mut theirs = settings();
    theirs["hooks"] = json!({
        "PreToolUse": [
            { "matcher": "Bash", "hooks": [hook(1), hook(2)] },
            { "matcher": "Edit", "hooks": [hook(3)] },
        ],
        "SessionStart": [{ "hooks": [hook(4)] }],
        "Stop": [{ "hooks": [hook(5), hook(6)] }],
    });
    site.write(SETTINGS, &theirs.to_string());
    let profile = site.read("config/harness/claude.toml");
    let theirs_to_write = "\"others\" = [\"hooks\"]\n";
    assert!(profile.contains(theirs_to_write), "{profile}");
    site.write(
        "config/harness/claude.toml",
        &profile.replace(theirs_to_write, ""),
    );

    let text = said(&site.drift());
    let goes = "a table of 3 with 6 entries: none stays";
    let row = format!(",hooks,changed,a table of 0,{goes}\n");
    assert!(text.contains(&row), "{text}");
    let done = site.apply();

    let text = said(&done);
    let row = format!("  orchard,claude,hooks,set,{goes}\n");
    assert!(text.contains(&row), "{text}");
    assert!(
        text.contains("keys[2]{arena,harness,key,how,found}:\n"),
        "{text}"
    );
    // A key that was not there took nothing away.
    let new = "  orchard,claude,env.DISABLE_AUTOUPDATER,set,\"\"\n";
    assert!(text.contains(new), "{text}");
    assert_eq!(site.json(SETTINGS)["hooks"], json!({}));
    let kept = site.json("user/.claude/settings.json.maykr-bak");
    assert_eq!(kept["hooks"], theirs["hooks"], "the copy has them");
}

/// A declared key has a value that may be shown, and what stands there in
/// place of it has not: a proxy has a login in its address.
#[test]
fn a_text_that_was_found_is_not_shown_under_a_declared_key_either() {
    let site = Site::new();
    let mut theirs = settings();
    theirs["cleanupPeriodDays"] = json!(99);
    theirs["env"]["HTTPS_PROXY"] = json!(format!("http://me:{SECRET}@proxy.invalid"));
    theirs["env"]["RETRIES"] = json!([SECRET]);
    // A text that says what an adapter says of a table is still a text.
    theirs["outputStyle"] = json!(format!("a table of {SECRET}"));
    theirs["verbose"] = json!(true);
    site.write(SETTINGS, &theirs.to_string());
    let ours = "[managed]\ncleanupPeriodDays = 30\n\"env.HTTPS_PROXY\" = \"\"\n\
                \"env.RETRIES\" = \"3\"\nmodel = \"opus\"\noutputStyle = \"plain\"\n\
                verbose = false\n[held]\n";
    site.write("config/harness/claude.toml", ours);

    let shown = site.drift();
    let done = site.apply();

    let found: Vec<(&str, &str)> = (shown.drift.iter())
        .map(|row| (row.key.as_str(), row.found.as_str()))
        .collect();
    let all = [
        ("cleanupPeriodDays", "99"),
        ("env.HTTPS_PROXY", "another text"),
        ("env.RETRIES", "a list of 1: none stays"),
        ("model", "another text"),
        ("outputStyle", "another text"),
        ("verbose", "true"),
    ];
    assert_eq!(found, all);
    // What is declared is what will be there.
    let text = said(&shown);
    assert!(
        text.contains("model,changed,\"'opus'\",another text\n"),
        "{text}"
    );
    said(&done);
    // A panic prints no more than the answer does.
    for debug in [format!("{shown:?}"), format!("{done:?}")] {
        assert!(!debug.contains(SECRET), "{debug}");
    }
    assert_eq!(site.json(SETTINGS)["model"], json!("opus"));
}

/// The names of a file are anybody's, and one may move the cursor, or turn
/// the line round, and show a row that is none.
#[test]
fn a_name_with_characters_nobody_sees_is_written_out() {
    let site = Site::new();
    let odd = json!({
        "a\u{1b}[2J": SECRET,
        "b\rnothing": SECRET,
        "c\u{202e}drow": SECRET,
        "d\u{200b}e": SECRET,
        "f\u{2028}g": SECRET,
        "h\ti": SECRET,
        "\u{e4}\u{f6}\u{fc} \u{1f600}": SECRET,
    });
    site.write(SETTINGS, &odd.to_string());

    let text = said(&site.drift());

    for name in [
        ",a\\u{1b}[2J\n",
        ",b\\u{d}nothing\n",
        ",c\\u{202e}drow\n",
        ",d\\u{200b}e\n",
        ",f\\u{2028}g\n",
        ",h\\u{9}i\n",
        ",\u{e4}\u{f6}\u{fc} \u{1f600}\n",
    ] {
        assert!(text.contains(name), "{name:?}: {text}");
    }
}

/// A person may keep these files in a repository of their own, and link to
/// them. The two kinds of file come out of that in different ways, and only
/// one of them is read there afterwards.
#[test]
fn a_file_that_is_a_link_is_named_with_where_it_leads_and_what_becomes_of_it() {
    let site = Site::with_texts();
    // Two keys of the settings differ, and it is still one link.
    let profile = site.read("config/harness/claude.toml");
    let profile = profile.replace("\"others\" = [\"hooks\"]\n", "");
    site.write("config/harness/claude.toml", &profile);
    for (name, own) in [(CLAUDE, "dotfiles/rules.md"), (SETTINGS, "dotfiles/s.json")] {
        site.write(own, &site.read(name));
        fs::remove_file(site.path(name)).unwrap();
        symlink(site.path(own), site.path(name)).unwrap();
    }
    let row = |file: &str, own: &str, what: &str| {
        let (file, own) = (site.path(file), site.path(own));
        format!(
            "  orchard,{},{},\"{what}\"\n",
            file.display(),
            own.display()
        )
    };
    let cut = "a file takes the place of the link, and what it leads to stays as it is";
    let kept = "the link stays, and the file it leads to is written";
    let rows = [
        "links[2]{arena,file,leads_to,then}:\n".to_owned(),
        row(SETTINGS, "dotfiles/s.json", kept),
        row(CLAUDE, "dotfiles/rules.md", cut),
    ];

    let shown = said(&site.drift());
    let done = site.apply();

    assert!(done.whole(), "{done}");
    assert_eq!(keys(&done).len(), 2, "{done}");
    for text in [shown, said(&done)] {
        assert!(rows.iter().all(|row| text.contains(row)), "{text}");
    }
    assert!(fs::read_link(site.path(CLAUDE)).is_err());
    assert_eq!(site.read(CLAUDE), COMMON);
    let theirs = format!("{SECRET} of claude\n");
    assert_eq!(site.read("dotfiles/rules.md"), theirs);
    let own = site.path("dotfiles/s.json");
    assert_eq!(fs::read_link(site.path(SETTINGS)).unwrap(), own);
    let env = &site.json("dotfiles/s.json")["env"];
    assert_eq!(env["DISABLE_AUTOUPDATER"], json!("1"));

    // Nothing is written, so no link is spoken of.
    for text in [said(&site.drift()), said(&site.apply())] {
        assert!(!text.contains("links["), "{text}");
    }
}

/// One file for all harnesses, and links to it, is how many keep them. Where
/// it is the file of another harness, that one is written first, and a link
/// that shows the right text by then is left alone. Nobody can say before
/// what a link shows then, so `drift` says what it depends on.
#[test]
fn a_link_to_the_file_of_another_harness_goes_when_it_does_not_get_the_same_text() {
    let site = Site::with_texts();
    for name in [CODEX, PI] {
        let _ = fs::remove_file(site.path(name));
        symlink(site.path(CLAUDE), site.path(name)).unwrap();
    }
    let row = |name: &str, then: &str| {
        let (file, own) = (site.path(name), site.path(CLAUDE));
        format!("{},{},{then}\n", file.display(), own.display())
    };

    let shown = said(&site.drift());
    let done = site.apply();

    let depends = "the link stays if it shows the declared text once the file it leads to is \
                   written; else a file takes its place";
    for name in [CODEX, PI] {
        assert!(shown.contains(&row(name, depends)), "{shown}");
    }
    assert!(done.whole(), "{done}");
    assert_eq!(written(&site, &done), [CLAUDE, SETTINGS, CODEX]);
    let cut = "\"a file takes the place of the link, and what it leads to stays as it is\"";
    let text = said(&done);
    assert!(text.contains("links[1]"), "{text}");
    assert!(text.contains(&row(CODEX, cut)), "{text}");
    assert_eq!(fs::read_link(site.path(PI)).unwrap(), site.path(CLAUDE));
    assert_eq!((&*site.read(PI), &*site.read(CODEX)), (COMMON, OWN));
    // Both that are written have what the person had beside them.
    let theirs = format!("{SECRET} of claude\n");
    let kept = site.read(&format!("{CLAUDE}.before-maykr"));
    assert_eq!(kept, theirs);
}

/// The other way to keep one file for all: it lies elsewhere, and every
/// harness has a link to it. None of the writes reaches it.
#[test]
fn links_to_one_file_elsewhere_all_go_and_it_stays() {
    let site = Site::with_texts();
    site.write("dotfiles/rules.md", SECRET);
    for name in [CLAUDE, CODEX, PI] {
        let _ = fs::remove_file(site.path(name));
        symlink(site.path("dotfiles/rules.md"), site.path(name)).unwrap();
    }

    let shown = said(&site.drift());
    let done = site.apply();

    assert!(done.whole(), "{done}");
    for text in [shown, said(&done)] {
        assert!(text.contains("links[3]"), "{text}");
        assert_eq!(text.matches("takes the place of").count(), 3, "{text}");
    }
    assert_eq!(site.read("dotfiles/rules.md"), SECRET);
    for (name, text) in [(CLAUDE, COMMON), (CODEX, OWN), (PI, COMMON)] {
        assert!(!site.path(name).is_symlink(), "{name}");
        assert_eq!(site.read(name), text);
        assert_eq!(site.read(&format!("{name}.before-maykr")), SECRET);
    }
}

/// A harness that fails says nothing of the file it had written before
/// that. A link that is gone is told all the same.
#[test]
fn a_link_that_went_before_the_harness_failed_is_told() {
    let site = Site::with_texts();
    site.write("dotfiles/rules.md", SECRET);
    fs::remove_file(site.path(CLAUDE)).unwrap();
    symlink(site.path("dotfiles/rules.md"), site.path(CLAUDE)).unwrap();
    // The settings come after the text, and no copy of them can be made.
    fs::create_dir(site.path("user/.claude/settings.json.maykr-bak")).unwrap();

    let done = site.apply();

    let text = said(&done);
    assert!(!done.whole() && done.failed.len() == 1, "{text}");
    assert_eq!(site.read(CLAUDE), COMMON);
    let row = site.path(CLAUDE).display().to_string();
    assert!(
        text.contains("links[1]{arena,file,leads_to,then}:\n"),
        "{text}"
    );
    assert!(text.contains(&format!("  orchard,{row},")), "{text}");
}

/// Without an Arena nobody was looked at, and "as declared" would be said of
/// no host at all.
#[test]
fn a_file_that_declares_no_arena_is_an_error_and_not_a_host_as_declared() {
    let site = Site::with_texts();
    let before = site.files();
    for nothing in ["", "# later\n", "arena = []\n"] {
        site.write("config/arenas.toml", nothing);
        let looked = drift(&site.home(), None).map(|_| ());
        for refused in [looked, apply(&site.home(), None).map(|_| ())] {
            let refused = refused.expect_err("no host");
            assert!(refused.contains("declares no arena"), "{refused}");
        }
    }
    for name in FILES {
        assert_eq!(site.files().get(name), before.get(name), "{name}");
    }
}

/// `not_set_up` is a quiet word: nobody uses that harness there. It is not
/// said where something is in the way, or where nobody may look.
#[test]
fn a_harness_that_is_there_and_cannot_be_looked_at_is_not_called_not_set_up() {
    type Break = fn(&Site);
    let pipe = |site: &Site| {
        let made = Command::new("mkfifo").arg(site.path(CODEX)).status();
        assert!(made.unwrap().success());
    };
    let cases: [(&str, Break, &str); 5] = [
        (
            "a file in place of the directory",
            |site| drop(site.write("user/.codex", SECRET)),
            "it is no directory",
        ),
        (
            "a link that leads nowhere in its place",
            |site| symlink("nowhere", site.path("user/.codex")).unwrap(),
            "it is a link that leads nowhere",
        ),
        (
            "a directory nobody may enter",
            |site| {
                fs::create_dir(site.path("user/.codex")).unwrap();
                let shut = fs::Permissions::from_mode(0o000);
                fs::set_permissions(site.path("user/.codex"), shut).unwrap();
            },
            "denied",
        ),
        (
            "a directory in place of the file",
            |site| fs::create_dir_all(site.path(CODEX)).unwrap(),
            "it is no file",
        ),
        (
            "a pipe in place of the file",
            |site| fs::create_dir(site.path("user/.codex")).unwrap(),
            "it is no file",
        ),
    ];
    for (what, put, says) in cases {
        let site = Site::with_texts();
        fs::remove_dir_all(site.path("user/.codex")).unwrap();
        put(&site);
        if what.starts_with("a pipe") {
            pipe(&site);
        }
        // Whoever is root may enter every directory.
        let shut = says != "denied" || fs::read_dir(site.path("user/.codex")).is_err();

        let shown = site.drift();
        let done = site.apply();
        let found = site.checked();
        if says == "denied" {
            let open = fs::Permissions::from_mode(0o755);
            fs::set_permissions(site.path("user/.codex"), open).unwrap();
        }
        if !shut {
            continue;
        }

        assert_eq!(written(&site, &done), [CLAUDE, SETTINGS, PI], "{what}");
        assert!(!done.whole() && !shown.whole(), "{what}: {done}");
        for looked in [&shown, &done.after] {
            assert_eq!(looked.not_set_up, [], "{what}");
            let [(_, Some(Kind::Codex), why)] = &looked.not_looked_at[..] else {
                panic!("{what}: {looked}");
            };
            assert!(why.contains(says), "{what}: {why}");
        }
        said(&done);
        let codex = &found[1];
        assert_eq!(codex.status, Status::Wrong, "{what}: {codex:?}");
        assert!(codex.message.contains(says), "{what}: {codex:?}");
        assert!(!codex.fix.contains("maykrd apply"), "{what}: {codex:?}");
    }
}

/// Of a home that belongs to another user nobody knows what is in it. That
/// is no host as declared.
#[test]
fn a_home_nobody_may_look_into_is_not_as_declared() {
    let site = Site::with_texts();
    let home = site.path("user");
    let mode = |bits| fs::set_permissions(&home, fs::Permissions::from_mode(bits)).unwrap();
    mode(0o000);
    if fs::read_dir(&home).is_ok() {
        // Whoever is root may.
        mode(0o755);
        return;
    }

    let (looked, applied) = (site.drift(), site.apply());
    let found = site.checked();
    mode(0o755);

    for looked in [&looked, &applied.after] {
        assert_eq!(
            (looked.not_set_up.len(), looked.not_looked_at.len()),
            (0, 3)
        );
        assert!(said(looked).contains("denied"), "{looked}");
    }
    assert!(!applied.whole() && applied.written.is_empty(), "{applied}");
    assert!(found.iter().all(|line| line.status == Status::Wrong));
}

/// The state of a host on which vega 1.0 runs beside maykr, before the texts
/// are declared.
#[test]
fn drift_names_the_one_key_that_is_ours_the_nine_of_others_and_what_nobody_declared() {
    let site = Site::new();
    site.write(SETTINGS, &settings().to_string());

    let shown = site.drift();

    let ours = expected(&[(SETTINGS, "env.DISABLE_AUTOUPDATER", "missing")]);
    assert_eq!(rows(&site, &shown.drift), ours);
    assert_eq!(shown.drift[0].declared, "\"1\"");
    assert_eq!(shown.held.len(), 9, "{shown}");
    let hooks = (Kind::Claude, "hooks".to_owned(), "others".to_owned());
    assert!(shown.held.contains(&hooks), "{shown}");
    let line = (Kind::Claude, "statusLine".to_owned(), "vega 1.0".to_owned());
    assert!(shown.held.contains(&line), "{shown}");
    let nobodys: Vec<&str> = (shown.undeclared.iter())
        .map(|(_, _, key)| key.as_str())
        .collect();
    assert_eq!(nobodys, ["enabledPlugins.mine@home", "env.EDITOR", "model"]);
    // Three tables, also where one has no row.
    let text = said(&shown);
    for head in [
        "drift[1]{arena,file,key,how,declared,found}:\n",
        "held[9]{harness,key,owner}:\n",
        "undeclared[3]{arena,file,key}:\n",
    ] {
        assert!(text.contains(head), "{text}");
    }

    // A default that is not set is written too, and is said to be one.
    let mut without = settings();
    without.as_object_mut().unwrap().remove("theme");
    site.write(SETTINGS, &without.to_string());
    let profile = site.read("config/harness/claude.toml");
    let theirs = "    \"theme\",\n";
    assert!(profile.contains(theirs));
    site.write("config/harness/claude.toml", &profile.replace(theirs, ""));
    let shown = site.drift();
    let theme = shown.drift.iter().find(|row| row.key == "theme").unwrap();
    assert_eq!((theme.how, &*theme.declared), ("default", "\"dark\""));
    let done = site.apply();
    assert!(keys(&done).contains(&("theme", "default")), "{done}");
    assert_eq!(site.json(SETTINGS)["theme"], json!("dark"));
}

#[test]
fn one_refused_text_stops_every_write() {
    let cases = [
        (
            "config/instructions.md",
            "Be brief.\nAsk vega.\n",
            "line 2 names vega",
        ),
        (
            "config/harness/codex.md",
            "MAYKR_TOKEN\n",
            "line 1 names maykr",
        ),
        ("config/harness/pi.md", " \n", "it is empty"),
        // A profile that is refused too: what it holds back is not known.
        (
            "config/harness/claude.toml",
            "[held]\nothers = 1\n",
            "others",
        ),
    ];
    for (file, text, says) in cases {
        let site = Site::with_texts();
        let good = fs::read_to_string(site.path(file)).unwrap_or(COMMON.to_owned());
        site.write(file, text);
        let before = site.files();

        let looked = drift(&site.home(), None).expect_err("a refused file");
        let refused = apply(&site.home(), None).expect_err("a refused file");

        for error in [&looked, &refused] {
            let path = site.path(file).display().to_string();
            assert!(error.contains(&path) && error.contains(says), "{error}");
            // The common text is for two harnesses, and is named once.
            assert_eq!(error.matches(&path).count(), 1, "{error}");
        }
        assert!(refused.contains("nothing was written"), "{refused}");
        assert_eq!(site.files(), before, "{file}");
        // The check has it as one line.
        let report = check(&site.home());
        let name = file.strip_prefix("config/").unwrap();
        let lines = report.about(name);
        assert_eq!((lines.len(), lines[0].status), (1, Status::Wrong));
        assert!(lines[0].message.contains(says), "{report}");
        assert!(lines[0].fix.contains("maykrd apply"), "{report}");

        site.write(file, &good);
        assert!(site.apply().whole(), "{file}");
    }

    // Whoever corrects them hears of all at once.
    let site = Site::with_texts();
    site.write("config/instructions.md", "vega\n");
    site.write("config/harness/codex.md", "");
    let refused = apply(&site.home(), None).unwrap_err();
    for file in ["config/instructions.md", "config/harness/codex.md"] {
        let path = site.path(file).display().to_string();
        assert!(refused.contains(&path), "{refused}");
    }
}

/// A profile that `maykrd init` wrote before there was such a table: nobody
/// has said that others write there, and `hooks = {}` would delete theirs.
#[test]
fn without_the_table_of_held_keys_only_texts_are_written_and_the_output_says_what_to_add() {
    let site = Site::with_texts();
    let old = site.without_the_table();
    let before = site.read(SETTINGS);
    let left = expected(&[
        (SETTINGS, "env.DISABLE_AUTOUPDATER", "missing"),
        (SETTINGS, "hooks", "changed"),
        (SETTINGS, "statusLine", "changed"),
    ]);

    let shown = site.drift();
    let texts = [CLAUDE, CODEX, PI];
    let named: Vec<String> = (rows(&site, &shown.drift).into_iter())
        .map(|(file, _, _)| file)
        .collect();
    assert_eq!(named, texts);
    let done = site.apply();

    assert_eq!(site.read(SETTINGS), before);
    assert_eq!(written(&site, &done), texts);
    assert!(!done.whole() && done.keys.is_empty(), "{done}");
    let file = site
        .path("config/harness/claude.toml")
        .display()
        .to_string();
    for (kept, text) in [(&shown.left, said(&shown)), (&done.after.left, said(&done))] {
        let kept: Vec<Row> = kept.iter().map(|(row, _)| row.clone()).collect();
        assert_eq!(rows(&site, &kept), left);
        assert!(text.contains("left[3]{arena,file,key,how,why}:"), "{text}");
        assert!(text.contains(",hooks,changed,the profile has no [held]\n"));
        assert!(
            text.contains(&format!("{file} has no table [held]")),
            "{text}"
        );
    }

    // An empty table is offered too, and does more than it seems to.
    let first = "run `maykrd drift` again before `maykrd apply`: an empty one";
    assert!(said(&shown).contains(first), "{shown}");

    // What stands there is what a person has to add, as it is.
    let text = said(&done);
    let table = text.lines().skip_while(|line| *line != "  [held]");
    let table: Vec<&str> = table.take_while(|line| line.starts_with("  ")).collect();
    site.write(
        "config/harness/claude.toml",
        &format!("{old}{}\n", table.join("\n")),
    );
    assert_eq!(site.drift().held.len(), 9);
    let done = site.apply();
    assert!(done.whole(), "{done}");
    assert_eq!(keys(&done), [("env.DISABLE_AUTOUPDATER", "set")]);
    assert_eq!(site.json(SETTINGS)["hooks"], settings()["hooks"]);
    assert!(!said(&site.drift()).contains("has no table"));

    // Nobody is asked for a table when there is no setting to write.
    let nothing_to_write = "instructions = \"Be brief.\"\n";
    site.write("config/harness/claude.toml", nothing_to_write);
    assert!(!said(&site.drift()).contains("has no table"));
}

/// Nothing is declared but a text. The settings are nobody's business then.
#[test]
fn without_a_profile_the_text_is_written_and_no_key_is_called_undeclared() {
    let site = Site::with_texts();
    let profile = site.path("config/harness/claude.toml");
    fs::remove_file(&profile).unwrap();
    let before = site.read(SETTINGS);

    let shown = site.drift();
    assert!(shown.undeclared.is_empty() && shown.left.is_empty());
    let text = said(&shown);
    assert!(
        text.contains(&format!("{} is not there", profile.display())),
        "{text}"
    );
    assert!(text.contains("maykrd init"), "{text}");
    // The others have none either, and nothing would write them one.
    assert!(!text.contains("codex.toml"), "{text}");
    let done = site.apply();

    assert!(done.whole(), "{done}");
    assert_eq!(written(&site, &done), [CLAUDE, CODEX, PI]);
    assert_eq!(site.read(SETTINGS), before);

    // Without any text there is nothing at all, and that is an error.
    fs::remove_file(site.path("config/instructions.md")).unwrap();
    assert!(drift(&site.home(), None).is_ok(), "codex has its own");
    fs::remove_file(site.path("config/harness/codex.md")).unwrap();
    for nothing in [
        drift(&site.home(), None).map(|_| ()),
        apply(&site.home(), None).map(|_| ()),
    ] {
        let nothing = nothing.unwrap_err();
        assert!(nothing.contains("nothing is declared"), "{nothing}");
        assert!(nothing.contains("maykrd init"), "{nothing}");
    }
}

#[test]
fn a_link_that_leads_nowhere_stops_its_harness_and_no_other() {
    let site = Site::with_texts();
    let link = site.path(CODEX);
    fs::remove_file(&link).unwrap();
    symlink("nowhere", &link).unwrap();

    let shown = site.drift();
    let done = site.apply();

    assert_eq!(written(&site, &done), [CLAUDE, SETTINGS, PI]);
    // Nobody tries to write what could not be looked at.
    assert!(!done.whole() && done.failed.is_empty(), "{done}");
    for looked in [&shown, &done.after] {
        assert!(!looked.whole());
        let [(_, harness, why)] = &looked.not_looked_at[..] else {
            panic!("{looked}");
        };
        assert_eq!(*harness, Some(Kind::Codex));
        assert!(why.contains("leads nowhere"), "{why}");
    }
    assert!(said(&done).contains("not_looked_at[1]"), "{done}");
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("nowhere"));
    // The check says it too, once.
    let found = site.checked();
    let codex = &found[1];
    assert_eq!(codex.status, Status::Wrong);
    assert!(codex.message.contains("leads nowhere"), "{codex:?}");
    assert!(!codex.fix.is_empty());
    // Without a text for it the file is nobody's trouble but the person's.
    let sources = ["config/instructions.md", "config/harness/codex.md"].map(|name| site.path(name));
    let texts = sources.clone().map(|source| fs::read(source).unwrap());
    sources
        .iter()
        .for_each(|source| fs::remove_file(source).unwrap());
    let codex = &site.checked()[1];
    assert_eq!((codex.status, &*codex.fix), (Status::Note, ""));
    assert!(codex.message.contains("leads nowhere"), "{codex:?}");
    for (source, text) in sources.iter().zip(texts) {
        fs::write(source, text).unwrap();
    }

    fs::remove_file(&link).unwrap();
    let done = site.apply();
    assert_eq!(written(&site, &done), [CODEX]);
    assert!(done.whole(), "{done}");
}

/// A login may stand right where such a file is broken, so what is said of it
/// is the place and nothing it holds. One with a key in it twice can be read,
/// and nobody can say what a change of it would do.
#[test]
fn settings_that_cannot_be_used_stop_their_harness_and_nothing_of_them_is_shown() {
    let broken = format!("{{\"apiKeyHelper\": \"{SECRET}\" {SECRET}}}\n");
    let twice = format!("{{\"env\": {{\"A\": \"{SECRET}\"}}, \"env\": {{}}}}\n");
    for (settings, reason) in [(broken, "it is not JSON"), (twice, "twice")] {
        let site = Site::with_texts();
        site.write(SETTINGS, &settings);

        let shown = site.drift();
        let done = site.apply();

        // Its text waits too: a harness is written as a whole, or a person
        // looks first.
        assert_eq!(written(&site, &done), [CODEX, PI]);
        assert!(!done.whole());
        said(&done);
        said(&shown);
        for looked in [&shown, &done.after] {
            let [(_, harness, why)] = &looked.not_looked_at[..] else {
                panic!("{looked}");
            };
            assert_eq!(*harness, Some(Kind::Claude));
            assert!(why.contains("settings.json"), "{why}");
            assert!(why.contains(reason), "{why}");
        }
        let (code, text) = site.maykrd(&["apply"], &[]);
        assert_eq!(code, Some(1), "{text}");
        site.checked();
        assert_eq!(site.read(SETTINGS), settings);
    }
}

#[test]
fn a_harness_that_cannot_be_written_stops_no_other_and_what_is_left_is_shown() {
    let site = Site::with_texts();
    // Where the first copy belongs lies something else.
    let blocked = site.path("user/.claude/CLAUDE.md.before-maykr");
    fs::create_dir(&blocked).unwrap();

    let done = site.apply();

    assert_eq!(written(&site, &done), [CODEX, PI]);
    let [(_, harness, _)] = &done.failed[..] else {
        panic!("{done}");
    };
    assert_eq!((*harness, done.whole()), (Kind::Claude, false));
    // What is left is what a look finds, and not what was meant.
    let left = rows(&site, &done.after.drift);
    assert_eq!(left, rows(&site, &site.drift().drift));
    let text = said(&done);
    assert!(text.contains("failed[1]{arena,harness,reason}:"), "{text}");
    assert!(text.contains("drift[2]"), "{text}");
    assert!(text.contains("may be written already"), "{text}");
    assert!(text.contains("not every file is as declared"), "{text}");

    fs::remove_dir(&blocked).unwrap();
    let done = site.apply();
    assert_eq!(written(&site, &done), [CLAUDE, SETTINGS]);
    assert!(done.whole(), "{done}");
}

/// Two users of this host, each an Arena of its own. There is one text per
/// harness for all of them.
#[test]
fn no_source_is_offered_two_texts_and_one_arena_can_be_written_alone() {
    let site = Site::new();
    let mut arenas = site.read("config/arenas.toml");
    arenas.push_str(&arena("workshop", &site.path("other"), ""));
    site.write("config/arenas.toml", &arenas);
    site.write(CLAUDE, "one\n");
    site.write("other/.claude/CLAUDE.md", "two\n");
    site.write("other/.codex/AGENTS.md", "one\n");
    site.write("other/.pi/agent/AGENTS.md", "three\n");

    let found = site.checked();

    let fixes: Vec<(&str, &str)> = found
        .iter()
        .map(|line| (line.name.as_str(), line.fix.as_str()))
        .collect();
    let first = "instructions claude@orchard";
    let [(name, common), (_, two), (_, one), (_, three)] = fixes[..] else {
        panic!("{found:?}");
    };
    assert_eq!(name, first);
    assert!(common.ends_with("/config/instructions.md"), "{common}");
    let names_the_first = |fix: &str| fix.contains(first) && !fix.contains("cp ");
    assert!(names_the_first(two) && two.contains("by hand"), "{two}");
    assert!(names_the_first(one) && !one.contains("by hand"), "{one}");
    assert!(three.ends_with("/config/harness/pi.md"), "{three}");

    sh(common);
    sh(three);
    let before = site.files();
    let done = apply(&site.home(), Some(&"workshop".parse().unwrap())).unwrap();
    let theirs = ["other/.claude/CLAUDE.md", "other/.claude/settings.json"];
    assert_eq!(written(&site, &done), theirs);
    assert!(done.whole(), "{done}");
    let after = site.files();
    for name in FILES {
        assert_eq!(after.get(name), before.get(name), "{name}");
    }
    assert!(!site.drift().as_declared());
}

/// The least a `tools.toml` has, with `ssh` in place of the real one.
fn tools(ssh: &str, harness: &str) -> String {
    let names = ["store", "mux", "git", "maykr", "shim"];
    let programs: String = names
        .iter()
        .map(|name| format!("{name} = \"/usr/bin/false\"\n"))
        .collect();
    format!("{programs}path = []\nssh = {ssh:?}\n[harness]\n{harness} = \"/usr/bin/false\"\n")
}

#[test]
fn a_harness_nobody_has_set_up_is_named_and_nothing_is_made_up_for_it() {
    let site = Site::with_texts();
    fs::remove_dir_all(site.path("user/.codex")).unwrap();
    fs::remove_dir_all(site.path("user/.pi")).unwrap();

    let shown = site.drift();
    let done = site.apply();

    assert_eq!(written(&site, &done), [CLAUDE, SETTINGS]);
    assert!(done.whole() && shown.whole(), "{done}");
    for looked in [&shown, &done.after] {
        let not_there: Vec<Kind> = (looked.not_set_up.iter())
            .map(|(_, harness, _)| *harness)
            .collect();
        assert_eq!(not_there, [Kind::Codex, Kind::Pi]);
    }
    assert!(said(&done).contains("not_set_up[2]"), "{done}");
    assert!(!site.path("user/.codex").exists() && !site.path("user/.pi").exists());
    let found = site.checked();
    let codex = &found[1];
    assert_eq!(codex.status, Status::Note);
    assert!(codex.message.contains("~/.codex is not there"), "{codex:?}");

    // One the daemon is to run there is missing.
    site.write("config/tools.toml", &tools("/usr/bin/false", "codex"));
    let shown = site.drift();
    assert!(!shown.whole(), "{shown}");
    let text = said(&shown);
    assert!(text.contains("not been set up"), "{text}");
    assert_eq!(shown.not_set_up.len(), 1, "{shown}");

    // And a home that is not there is no harness that is not set up.
    site.write(
        "config/arenas.toml",
        &arena("orchard", &site.path("elsewhere"), ""),
    );
    let shown = site.drift();
    let [(_, None, why)] = &shown.not_looked_at[..] else {
        panic!("{shown}");
    };
    assert!(why.contains("elsewhere"), "{why}");
}

/// The site with a second Arena that is another host, reached by a script
/// in the place of ssh. It notes every call. The home of the user there lies
/// in `far.there`, and `RUNS_IT` has it in its place only while a command
/// runs: whoever looks for it on this host finds nothing.
fn with_another_host(script: &str) -> Site {
    let site = Site::with_texts();
    let ssh = site.path("bin/ssh");
    let far = site.path("far");
    let script = script.replace("FAR", &far.display().to_string());
    let calls = site.path("calls");
    site.write(
        "bin/ssh",
        &format!("#!/bin/sh\necho called >> '{}'\n{script}", calls.display()),
    );
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
    site.write(
        "config/tools.toml",
        &tools(&ssh.display().to_string(), "claude"),
    );
    let mut arenas = site.read("config/arenas.toml");
    arenas.push_str(&arena(
        "triton",
        &far,
        "reach = \"ssh:agent@triton.invalid\"\n",
    ));
    site.write("config/arenas.toml", &arenas);
    for harness in [".claude", ".codex"] {
        fs::create_dir_all(site.path("far.there").join(harness)).unwrap();
    }
    site.write("far.there/.claude/settings.json", &settings().to_string());
    let theirs = format!("{COMMON}{SECRET}\n");
    site.write("far.there/.claude/CLAUDE.md", &theirs);
    site
}

const RUNS_IT: &str = r#"for command in "$@"; do :; done
/bin/mv 'FAR.there' 'FAR'
env -i HOME='FAR' /bin/sh -c "$command"
code=$?
/bin/mv 'FAR' 'FAR.there'
exit $code
"#;

#[test]
fn another_host_is_looked_at_and_nothing_is_written_there() {
    let site = with_another_host(RUNS_IT);
    let there = |site: &Site| -> Vec<_> {
        let all = site.files().into_iter();
        all.filter(|(name, _)| name.starts_with("far")).collect()
    };
    let before = there(&site);

    let shown = site.drift();
    let done = site.apply();

    assert_eq!(there(&site), before);
    assert!(done.failed.is_empty(), "nobody tried: {done}");
    // The table `drift` has only what is written, and that is nothing of
    // there.
    let named = rows(&site, &shown.drift);
    assert!(
        named
            .iter()
            .all(|(file, _, _)| FILES.contains(&file.as_str()))
    );
    assert_eq!(
        (named.len(), written(&site, &done)),
        (4, FILES.map(str::to_owned).to_vec())
    );
    assert!(!done.whole(), "{done}");
    for looked in [&shown, &done.after] {
        assert!(looked.whole(), "{looked}");
        let left: Vec<Row> = looked.left.iter().map(|(row, _)| row.clone()).collect();
        let all = expected(&[
            (
                "far/.claude/settings.json",
                "env.DISABLE_AUTOUPDATER",
                "missing",
            ),
            ("far/.claude/CLAUDE.md", "instructions", "changed"),
            ("far/.codex/AGENTS.md", "instructions", "missing"),
        ]);
        assert_eq!(rows(&site, &left), all);
        assert!(
            looked
                .left
                .iter()
                .all(|(_, why)| why.contains("another host"))
        );
        // Nobody has set up the third harness there.
        let (_, harness, _) = &looked.not_set_up[0];
        assert_eq!((looked.not_set_up.len(), *harness), (1, Kind::Pi));
    }
    said(&shown);
    said(&done);
    // The check compares there too, and does not send anybody to `apply`.
    let found = site.checked();
    let claude = (found.iter()).find(|line| line.name == "instructions claude@triton");
    let claude = claude.expect("a line");
    assert_eq!(claude.status, Status::Wrong);
    assert!(
        claude.message.ends_with("1 line more, 0 less"),
        "{claude:?}"
    );
    assert!(claude.fix.contains("by hand"), "{claude:?}");
    assert!(!claude.fix.contains("maykrd apply"), "{claude:?}");

    // Where only codex has a text, no other file from there is spoken of:
    // it is nobody's source.
    fs::remove_file(site.path("config/instructions.md")).unwrap();
    let found = site.checked();
    let there = found.iter().filter(|line| line.name.ends_with("@triton"));
    let there: Vec<&str> = there.map(|line| line.name.as_str()).collect();
    assert_eq!(there, ["instructions codex@triton"]);

    // One Arena alone, and nothing is left to do on it.
    let one = apply(&site.home(), Some(&"orchard".parse().unwrap())).unwrap();
    assert!(one.whole() && one.written.is_empty(), "{one}");
}

#[test]
fn a_host_that_does_not_answer_is_said_once_and_waited_for_once() {
    let away = "echo 'ssh: connect to host triton.invalid: timed out' >&2\nexit 255\n";
    let site = with_another_host(away);

    let shown = site.drift();

    let [(arena, None, _)] = &shown.not_looked_at[..] else {
        panic!("{shown}");
    };
    assert_eq!(arena.as_str(), "triton");
    assert_eq!(site.read("calls").lines().count(), 1);
    assert_eq!(shown.drift.len(), 4, "{shown}");
    // The others are written all the same.
    let done = site.apply();
    assert_eq!(written(&site, &done).len(), 4, "{done}");
    assert!(!done.whole());

    // The check names that Arena in a line of its own, and asks it about
    // these files only when a text is declared.
    let calls = || {
        fs::remove_file(site.path("calls")).unwrap();
        let found = site.checked();
        assert!(!found.iter().any(|line| line.name.ends_with("triton")));
        site.read("calls").lines().count()
    };
    let with_texts = calls();
    for source in ["config/instructions.md", "config/harness/codex.md"] {
        fs::remove_file(site.path(source)).unwrap();
    }
    assert!(calls() < with_texts);
}

/// On another host only the text of codex is compared. A setting that is
/// declared for it is not passed over: "as declared" would be a guess.
#[test]
fn a_harness_that_cannot_be_compared_on_another_host_is_said() {
    let site = with_another_host(RUNS_IT);
    site.write(
        "config/harness/codex.toml",
        "[managed]\ncheck_for_update_on_startup = false\n[held]\n",
    );

    let shown = site.drift();

    let mut there = shown.not_looked_at.iter();
    let there = there.find(|(arena, _, _)| arena.as_str() == "triton");
    let (_, harness, why) = there.expect("a row");
    assert_eq!(*harness, Some(Kind::Codex));
    assert!(why.contains("check_for_update"), "{why}");
    assert!(!shown.whole());

    // So is one that the daemon is to run on a host where nobody set it up.
    fs::remove_file(site.path("config/harness/codex.toml")).unwrap();
    fs::remove_dir_all(site.path("far.there/.codex")).unwrap();
    assert!(site.drift().whole());
    let mut tools = site.read("config/tools.toml");
    tools.push_str(
        "[arena.triton]\nmux = \"/bin/mux\"\ngit = \"/bin/git\"\nmaykr = \"/bin/maykr\"\n\
         shim = \"/bin/shim\"\npath = []\n[arena.triton.harness]\ncodex = \"/bin/codex\"\n",
    );
    site.write("config/tools.toml", &tools);
    let shown = site.drift();
    let [(arena, Some(Kind::Codex), why)] = &shown.not_looked_at[..] else {
        panic!("{shown}");
    };
    assert_eq!(arena.as_str(), "triton");
    assert!(why.contains("not been set up"), "{why}");
}

#[test]
fn a_file_without_a_source_is_named_with_the_command_that_makes_it_one() {
    // A home that the shell would take for three words.
    let site = Site::of("it's a user");
    let file = |name: &str| name.replace("user/", "it's a user/");
    let (rules, other) = (
        format!("{SECRET}\nBe brief.\n"),
        "Say who wrote a commit.\n",
    );
    site.write(&file(CLAUDE), &rules);
    site.write(&file(CODEX), other);
    site.write(&file(PI), &rules);
    fs::remove_dir_all(site.path("config/harness")).unwrap();
    let before = site.files();

    let found = site.checked();

    let names: Vec<&str> = found.iter().map(|line| line.name.as_str()).collect();
    let all = ["claude", "codex", "pi"].map(|harness| format!("instructions {harness}@orchard"));
    assert_eq!(names, all);
    assert!(found.iter().all(|line| line.status == Status::Note));
    assert!(
        found[0]
            .message
            .contains("~/.claude/CLAUDE.md (2 lines) is left alone"),
        "{found:?}"
    );
    assert!(found[1].message.contains("(1 line)"), "{found:?}");
    assert_eq!(site.files(), before, "a source is the person's to write");

    // Two texts never go to one source, and one text goes to one.
    assert!(found[2].fix.contains(&all[0]), "{found:?}");
    for line in &found[..2] {
        sh(&line.fix);
    }
    assert_eq!(site.read("config/instructions.md"), rules);
    assert_eq!(site.read("config/harness/codex.md"), other);
    let found = site.checked();
    let lines: Vec<(Status, &str)> = found
        .iter()
        .map(|line| (line.status, line.message.as_str()))
        .collect();
    let same = [
        (Status::Ok, "~/.claude/CLAUDE.md is instructions.md"),
        (Status::Ok, "~/.codex/AGENTS.md is harness/codex.md"),
        (Status::Ok, "~/.pi/agent/AGENTS.md is instructions.md"),
    ];
    assert_eq!(lines, same);
    // The files only change hands.
    let shown = site.drift();
    assert!(shown.drift.is_empty(), "{shown}");
}

/// What a person copies out of a line of the check: its last cell, as it is
/// printed.
fn pasted(text: &str, name: &str) -> String {
    let line = text.lines().find(|line| line.contains(name)).unwrap();
    let cell = match line.strip_suffix('"') {
        Some(line) => line.rsplit_once(",\""),
        None => line.rsplit_once(','),
    };
    cell.unwrap().1.to_owned()
}

/// A command of the check is there to be pasted. Neither the shell nor the
/// line it is printed in may make another one of it.
#[test]
fn a_command_as_it_is_printed_makes_one_copy_whatever_the_paths_are_called() {
    for user in [
        "two words",
        "it's",
        "a\"b",
        "q\"$(touch PWNED)\"q",
        "'\"$(touch PWNED)\"'",
        "$HOME",
        "$(touch PWNED)",
        "`touch PWNED`",
        "a;touch PWNED",
        "a&&touch PWNED",
        "line\ntouch PWNED\nline",
        "-rf",
        "a,b",
        "back\\slash\\",
        "\\\"b",
        "\\'",
        "tab\there",
        "!!",
        "#x *?[a]~{b,c}=<>|",
        "\u{e4}a\u{308}\u{1f600}",
        "a\u{202e}b\u{200b}",
        "\u{1b}[2J\r",
        // A digit after what is written as digits.
        "7\"7",
    ] {
        let site = Site::of(user);
        fs::write(site.path(user).join(".claude/CLAUDE.md"), "mine\n").unwrap();
        fs::create_dir(site.path("work")).unwrap();

        let (_, text) = site.maykrd(&["check"], &[]);

        let command = pasted(&text, "instructions claude@orchard");
        let before = site.files();
        for shell in ["bash", "zsh"] {
            let mut run = Command::new(shell);
            run.env_clear().env("PATH", "/usr/bin:/bin");
            run.env("HOME", site.path("nobody"));
            run.current_dir(site.path("work"));
            // Not every host has the second one.
            let Ok(ran) = run.args(["-c", &command]).output() else {
                assert_ne!(shell, "bash");
                continue;
            };
            assert!(ran.status.success(), "{user:?}: {command}: {ran:?}");
            let mut after = site.files();
            let copy = after.remove("config/instructions.md");
            let copy = copy.unwrap_or_else(|| panic!("{user:?}: {command}"));
            assert_eq!(copy.0, b"mine\n", "{user:?}: {command}");
            assert_eq!(after, before, "{user:?}: {command}");
            fs::remove_file(site.path("config/instructions.md")).unwrap();
        }
    }
}

#[test]
fn a_file_that_names_a_product_of_ours_is_said_to_with_its_lines_before_it_is_a_source() {
    let site = Site::new();
    site.write(CLAUDE, &format!("fine\n{SECRET} vega\n\nmaykr and vega\n"));
    // Nothing is in it, so it would make no source.
    site.write(CODEX, " \n");

    let found = site.checked();

    // And of a file that is not there nothing is said.
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].message.ends_with("in line 2, 4"), "{found:?}");
    assert!(!found[1].message.contains("in line"), "{found:?}");
    assert_eq!(found[1].fix, "");
    sh(&found[0].fix);
    let report = check(&site.home());
    let source = report.about("instructions.md");
    assert_eq!((source.len(), source[0].status), (1, Status::Wrong));
    assert!(source[0].message.contains("line 2 names vega"), "{report}");
    assert_eq!(site.checked(), []);
}

#[test]
fn the_check_says_which_instruction_file_differs_and_shows_no_text() {
    let site = Site::new();
    let source = "one\ntwo\nthree\n";
    site.write("config/instructions.md", source);
    site.write("config/harness/pi.md", "its own\n");
    site.write(CLAUDE, source);
    site.write(CODEX, &format!("one\n{SECRET}\ntwo\n{SECRET}\nthree\n"));
    let before = site.files();

    let found = site.checked();

    assert_eq!(site.files(), before);
    let [claude, codex, pi] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!((claude.status, &*claude.fix), (Status::Ok, ""));
    assert_eq!(codex.status, Status::Wrong);
    let two_more = "~/.codex/AGENTS.md is not instructions.md: 2 lines more, 0 less";
    assert_eq!(codex.message, two_more);
    assert!(codex.fix.starts_with("maykrd apply; or"), "{codex:?}");
    assert_eq!(pi.status, Status::Missing);
    let nothing = "~/.pi/agent/AGENTS.md is not there, and harness/pi.md is declared for it";
    assert_eq!((&*pi.message, &*pi.fix), (nothing, "maykrd apply"));

    // How many lines, each way, and never which.
    for (text, says) in [
        ("one\ntwo\n", "0 lines more, 1 less"),
        ("one\ntwo\ntwo\nfour\n", "2 lines more, 1 less"),
        ("three\ntwo\none\n", "the same lines in another order"),
        // The end of the last line is a difference too.
        ("one\ntwo\nthree", "1 line more, 1 less"),
        ("", "0 lines more, 3 less"),
    ] {
        site.write(CODEX, text);
        let found = site.checked();
        assert!(found[1].message.ends_with(says), "{text:?}: {found:?}");
    }

    // Whoever wants to keep the file for this harness alone can.
    site.write(CODEX, "only for codex\n");
    let fix = &site.checked()[1].fix;
    let (over_the_source, alone) = fix.split_once(", or for codex alone: ").unwrap();
    assert!(
        over_the_source.ends_with("/config/instructions.md"),
        "{fix}"
    );
    sh(alone);
    let found = site.checked();
    assert_eq!(found[1].message, "~/.codex/AGENTS.md is harness/codex.md");
    assert_eq!(found[0].status, Status::Ok);
    // Its own source is the only one there is then.
    site.write(CODEX, "changed\n");
    let fix = &site.checked()[1].fix;
    assert!(fix.ends_with("/config/harness/codex.md"), "{fix}");
    assert!(!fix.contains("alone"), "{fix}");
}

#[test]
fn a_person_starts_it_and_no_session_does() {
    let site = Site::with_texts();
    let before = site.files();

    // It is told apart from other mistakes, and nothing is written by one.
    let (code, text) = site.maykrd(&["apply", "--dry-run"], &[]);
    assert_eq!(code, Some(2), "{text}");
    let (code, text) = site.maykrd(&["apply", "--arena", "nowhere"], &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("no arena nowhere"), "{text}");
    let (code, text) = site.maykrd(&["apply", "--arena", "No Name"], &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("no name of an arena"), "{text}");
    for (name, value) in [
        ("MAYKR_TOKEN", "x"),
        ("MAYKR_TOKEN", ""),
        ("MAYKR_TOKEN_FILE", "/nowhere"),
        ("MAYKR_TOKEN_FILE", ""),
    ] {
        let (code, text) = site.maykrd(&["apply"], &[(name, value)]);
        assert_eq!(code, Some(1), "{text}");
        assert!(text.contains("this is a session"), "{text}");
    }
    let (code, text) = site.maykrd(&["drift", "--arena", "orchard"], &[]);
    assert_eq!(code, Some(0), "{text}");
    let next = "`maykrd apply --arena orchard` writes the rows of `drift`, and no other key\n";
    assert!(text.ends_with(next), "{text}");
    assert_eq!(site.files(), before);

    let (code, text) = site.maykrd(&["apply", "--arena", "orchard"], &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.starts_with("written[4]{arena,harness,file}:\n"),
        "{text}"
    );
    assert!(text.contains(".before-maykr"), "{text}");
    assert!(text.ends_with("every file is as declared now\n"), "{text}");
    let after = site.files();
    let (code, text) = site.maykrd(&["apply"], &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(text.ends_with("nothing was written: every file is as declared\n"));
    assert_eq!(site.files(), after);
    let (code, text) = site.maykrd(&["drift"], &[]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.ends_with("`maykrd apply` would write nothing\n"),
        "{text}"
    );

    // What is not as declared afterwards is told by the exit code too, and
    // so is what could not be looked at.
    site.without_the_table();
    let (code, text) = site.maykrd(&["apply"], &[]);
    assert_eq!(code, Some(1), "{text}");
    let (code, text) = site.maykrd(&["drift"], &[]);
    assert_eq!(code, Some(0), "{text}");
    fs::remove_file(site.path(PI)).unwrap();
    symlink("nowhere", site.path(PI)).unwrap();
    let (code, text) = site.maykrd(&["drift"], &[]);
    assert_eq!(code, Some(1), "{text}");
    assert!(site.maykrd(&["--help"], &[]).1.contains("maykrd apply"));
}
