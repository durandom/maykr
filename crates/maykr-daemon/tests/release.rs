//! A tool on an Arena that is another host, placed from a release in a
//! directory of the daemon's host: the contract of the Tool facade, the
//! checksum, the two disks, the running sessions, and a daemon that dies
//! at any point of a change.
//!
//! The other host is `FarArena`: no path of the daemon's disk may reach
//! it, and none of its paths is there on this one.

mod scratch;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use maykr_core::{
    ArenaExec, ArenaName, Call, CheckReport, ExecError, Installed, Ran, Tool, ToolError, ToolName,
    ToolVersion, Wanted,
};
use maykr_daemon::tools::{
    LocalExec, Minimum, Origin, Platform, Recipe, Release, ReleaseFile, ReleaseTool, Site,
};
use maykr_engine::{ManagedTool, Running, Sessions, Tools, Upgrade};
use maykr_testkit::FarArena;
use maykr_testkit::tool_contract::ToolBench;
use scratch::Scratch;

const GOOD: &str = "1.1.0";
const OTHER: &str = "1.2.0";
const BAD: &str = "1.3.0-broken";
const OLD: &str = "0.9.0";

const PREFIX: &str = "/far-arena-of-the-release-tests";

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

fn arena() -> ArenaName {
    "triton".parse().expect("an arena name")
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path in text").to_owned()
}

/// The tool is two programs, as maykr's own is.
#[derive(Debug, Clone)]
struct StandIn;

impl Recipe for StandIn {
    fn binary(&self) -> &str {
        "tool"
    }

    fn files(&self) -> Vec<&str> {
        vec!["tool", "helper"]
    }

    fn minimum(&self) -> Option<Minimum> {
        Some(Minimum {
            version: "1.0",
            needed_for: "the helper",
        })
    }

    fn version_call(&self, binary: &str) -> Call {
        Call::new(binary, &["version"])
    }

    fn read_version(&self, said: &str) -> Option<String> {
        Some(said.trim().strip_prefix("tool ")?.to_owned())
    }

    fn check(&self, site: &Site, binary: &str, _: &ToolVersion) -> CheckReport {
        let mut report = CheckReport::new();
        let passed = match site.run(&Call::new(binary, &["selftest"])) {
            Ok(ran) if ran.ok() => Ok(()),
            Ok(ran) => Err(ran.said()),
            Err(error) => Err(error.to_string()),
        };
        report.case("it passes its own test", passed);
        report
    }
}

/// The two hosts: the daemon's, with the directory the Slayer fills, and
/// the Arena.
struct Hosts {
    scratch: Scratch,
    far: FarArena,
    releases: BTreeMap<String, Release>,
}

impl Hosts {
    fn new(what: &str) -> Self {
        let scratch = Scratch::new(what);
        let (daemon, there) = (scratch.path().join("daemon"), scratch.path().join("there"));
        fs::create_dir_all(daemon.join("releases")).unwrap();
        fs::create_dir_all(there.join("home")).unwrap();
        let exec = LocalExec::new(arena(), there.join("home"));
        let far = FarArena::new(Rc::new(exec), &there, PREFIX).forbid(&daemon);
        let mut hosts = Self {
            scratch,
            far,
            releases: BTreeMap::new(),
        };
        for version in [GOOD, OTHER, BAD, OLD] {
            hosts.build(version);
        }
        hosts
    }

    fn daemon(&self) -> PathBuf {
        self.scratch.path().join("daemon")
    }

    fn archive(&self, version: &str) -> PathBuf {
        self.daemon().join("releases").join(file_of(version))
    }

    /// What a person does on a host of the Arena's kind: an archive of the
    /// two programs, in a directory of its own, and its checksum.
    fn build(&mut self, version: &str) {
        let build = self.scratch.path().join(format!("build-{version}"));
        let dir = build.join(format!("tool-{version}/bin"));
        fs::create_dir_all(&dir).unwrap();
        let selftest = if version == BAD {
            "echo 'it answers nothing' >&2; exit 1"
        } else {
            "exit 0"
        };
        // Larger than one piece, and hard to press.
        let mut filler = String::new();
        let mut state: u64 = 7;
        while filler.len() < 2_600_000 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            filler.push_str(&format!("{state:016x}"));
        }
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  version) echo \"tool {version}\"; exit 0;;\n  selftest) {selftest};;\nesac\nexit 0\n#{filler}\n"
        );
        for (name, text) in [("tool", script.as_str()), ("helper", "#!/bin/sh\nexit 0\n")] {
            fs::write(dir.join(name), text).unwrap();
            fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(dir.join("README"), "neither of them").unwrap();
        let archive = self.archive(version);
        let packed = Command::new("/usr/bin/tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(&build)
            .arg(format!("tool-{version}"))
            .status()
            .unwrap();
        assert!(packed.success());
        let release = self.release_of(version, &sum_of(&archive));
        self.releases.insert(version.to_owned(), release);
    }

    fn release_of(&self, wanted: &str, sha256: &str) -> Release {
        let platform = self.platform();
        Release {
            version: version(wanted),
            from: Origin::Directory(self.daemon().join("releases")),
            files: vec![(
                platform,
                ReleaseFile {
                    file: file_of(wanted),
                    sha256: sha256.to_owned(),
                },
            )],
        }
    }

    fn platform(&self) -> Platform {
        self.site(Rc::new(self.far.clone())).platform().unwrap()
    }

    fn root(&self) -> PathBuf {
        self.far.path("home/work/.maykr/tools/stand-in")
    }

    /// The path sessions would run the tool by.
    fn stable(&self) -> PathBuf {
        self.far.path("home/work/.maykr/tools/use/stand-in")
    }

    fn site(&self, exec: Rc<dyn ArenaExec>) -> Site {
        Site::new(exec, arena(), &text(&self.root()))
            .and_then(|site| site.with_stable(&text(&self.stable())))
            .expect("a site")
    }

    fn tool_over(&self, exec: Rc<dyn ArenaExec>, release: Option<Release>) -> ReleaseTool<StandIn> {
        ReleaseTool::new(self.site(exec), StandIn, "stand-in", release)
    }

    fn tool(&self, version: &str) -> ReleaseTool<StandIn> {
        let release = self.releases.get(version).cloned();
        self.tool_over(Rc::new(self.far.clone()), release)
    }

    fn tools_over(&self, exec: Rc<dyn ArenaExec>, version: &str) -> Tools {
        let release = self.releases.get(version).cloned();
        Tools::new().with(ManagedTool {
            name: name(),
            arena: arena(),
            tool: Box::new(self.tool_over(exec, release)),
            backup: None,
        })
    }

    fn upgrade(&self, version: &str, sessions: &dyn Sessions) -> Upgrade {
        let mut tools = self.tools_over(Rc::new(self.far.clone()), version);
        let mut done = tools.upgrade(&name(), None, sessions).unwrap();
        done.remove(0).outcome
    }

    /// What the program at the stable path says of itself, run over there.
    fn runs(&self) -> Option<String> {
        let program = text(&self.stable().join("tool"));
        let ran = self.far.run(&arena(), &Call::new(&program, &["version"]));
        let ran = ran.unwrap();
        ran.ok().then(|| ran.stdout.trim().to_owned())
    }

    /// What lies in the tool's directory on the Arena, by name.
    fn there(&self) -> Vec<String> {
        names(&self.far.real(&self.root()))
    }
}

fn file_of(version: &str) -> String {
    format!("tool-{version}.tar.gz")
}

fn sum_of(file: &Path) -> String {
    let said = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(file)
        .output()
        .or_else(|_| Command::new("sha256sum").arg(file).output())
        .unwrap();
    String::from_utf8(said.stdout).unwrap()[..64].to_owned()
}

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every file below a directory, with its size.
fn everything(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_owned()];
    while let Some(dir) = open.pop() {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let kind = entry.metadata().unwrap();
            if kind.is_dir() {
                open.push(entry.path());
            }
            found.push((entry.path(), if kind.is_dir() { 0 } else { kind.len() }));
        }
    }
    found.sort();
    found
}

fn name() -> ToolName {
    "stand-in".parse().unwrap()
}

/// Which sessions run, by the word of the test.
struct Said(Result<Vec<Running>, String>);

impl Sessions for Said {
    fn running(&self) -> Result<Vec<Running>, String> {
        self.0.clone()
    }
}

fn nobody() -> Said {
    Said(Ok(Vec::new()))
}

// The contract, with the release the case asks for.

struct Bench {
    hosts: Hosts,
}

impl Bench {
    fn any(&self) -> ReleaseTool<StandIn> {
        self.hosts.tool(GOOD)
    }
}

impl Tool for Bench {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.any().installed()
    }
    fn available(&self) -> Result<Wanted, ToolError> {
        self.any().available()
    }
    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        let named = match wanted {
            Wanted::Version(version) if self.hosts.releases.contains_key(version.as_str()) => {
                version.to_string()
            }
            _ => GOOD.to_owned(),
        };
        self.hosts.tool(&named).install(wanted)
    }
    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        self.any().check(version)
    }
    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        self.any().activate(version)
    }
    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        self.any().rollback()
    }
}

impl ToolBench for Bench {
    fn tool(&mut self) -> &mut dyn Tool {
        self
    }
    fn good(&self) -> ToolVersion {
        version(GOOD)
    }
    fn other(&self) -> ToolVersion {
        version(OTHER)
    }
    fn bad(&self) -> ToolVersion {
        version(BAD)
    }
    fn missing(&self) -> ToolVersion {
        version("9.9.9")
    }
    fn cut_off(&mut self) {
        self.hosts.far.away(true);
    }
}

mod a_release_on_another_host {
    maykr_testkit::tool_contract!(|| Box::new(super::Bench {
        hosts: super::Hosts::new("rel")
    }));
}

// The two disks.

#[test]
fn a_tool_is_placed_on_the_arena_and_nothing_of_it_on_the_daemons_disk() {
    let hosts = Hosts::new("two");
    let before = everything(&hosts.daemon());

    for (wanted, from) in [(GOOD, None), (OTHER, Some(GOOD))] {
        assert_eq!(
            hosts.upgrade(wanted, &nobody()),
            Upgrade::Upgraded {
                from: from.map(version),
                to: version(wanted),
                backup: None
            }
        );
        assert_eq!(hosts.runs(), Some(format!("tool {wanted}")));
    }

    assert_eq!(hosts.there(), [GOOD, OTHER, "active", "before"]);
    // The programs of the tool, and nothing else the archive holds.
    let version_dir = hosts.far.real(&hosts.root()).join(OTHER);
    assert_eq!(names(&version_dir), ["helper", "tool"]);
    assert_eq!(everything(&hosts.daemon()), before);
    assert!(!hosts.far.leaked());
}

#[test]
fn going_back_moves_the_stable_path_with_the_version() {
    let hosts = Hosts::new("back");
    hosts.upgrade(GOOD, &nobody());
    hosts.upgrade(OTHER, &nobody());

    let mut tools = hosts.tools_over(Rc::new(hosts.far.clone()), OTHER);
    let done = tools.rollback(&name(), None, &nobody()).unwrap().remove(0);

    assert!(
        matches!(done.outcome, Upgrade::RolledBack { .. }),
        "{done:?}"
    );
    assert_eq!(hosts.runs().as_deref(), Some("tool 1.1.0"));
}

#[test]
fn a_stable_path_somebody_moved_is_seen_and_the_next_upgrade_puts_it_right() {
    let hosts = Hosts::new("moved");
    hosts.upgrade(GOOD, &nobody());
    let link = hosts.far.real(&hosts.stable());
    fs::remove_file(&link).unwrap();

    let seen = hosts.tool(GOOD).installed();
    assert!(matches!(seen, Err(ToolError::Drifted { .. })), "{seen:?}");

    assert!(hosts.upgrade(GOOD, &nobody()).good());
    assert_eq!(hosts.runs().as_deref(), Some("tool 1.1.0"));
    assert_eq!(hosts.tool(GOOD).installed(), Ok(Some(version(GOOD))));
}

#[test]
fn a_stable_path_lies_outside_the_tools_own_directory() {
    let hosts = Hosts::new("stable");
    let site = || Site::new(Rc::new(hosts.far.clone()), arena(), "/t/mux").unwrap();
    for path in ["/t/mux", "/t/mux/active", "t/use/mux", "/t/use/mux/", ""] {
        assert!(site().with_stable(path).is_err(), "{path:?}");
    }
    assert!(site().with_stable("/t/use/mux").is_ok());
}

// The checksum.

#[test]
fn a_wrong_checksum_places_nothing_and_sends_nothing() {
    let hosts = Hosts::new("sum");
    hosts.upgrade(GOOD, &nobody());
    let before = everything(&hosts.scratch.path().join("there"));
    // The archive that lies there is not the one the Slayer named.
    let mut bytes = fs::read(hosts.archive(OTHER)).unwrap();
    bytes.push(b'\n');
    fs::write(hosts.archive(OTHER), bytes).unwrap();
    let calls = hosts.far.calls().len();

    let outcome = hosts.upgrade(OTHER, &nobody());

    let Upgrade::Failed { step, reason } = &outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(*step, "install");
    assert!(
        reason.contains("checksum") && reason.contains("tools.toml"),
        "{reason}"
    );
    assert_eq!(everything(&hosts.scratch.path().join("there")), before);
    let sent = &hosts.far.calls()[calls..];
    assert!(sent.iter().all(|call| call.stdin.is_none()), "{sent:?}");
}

#[test]
fn an_archive_that_arrives_changed_is_not_unpacked() {
    /// A connection that loses the end of whatever goes over.
    struct Losing(FarArena);
    impl ArenaExec for Losing {
        fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
            let mut call = call.clone();
            if let Some(text) = &mut call.stdin {
                text.truncate(text.len() / 8 * 4);
            }
            self.0.run(arena, &call)
        }
    }
    let hosts = Hosts::new("lost");
    let release = hosts.releases.get(GOOD).cloned();
    let mut tool = hosts.tool_over(Rc::new(Losing(hosts.far.clone())), release);

    let refused = tool.install(&Wanted::Version(version(GOOD)));

    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("on the arena")),
        "{refused:?}"
    );
    assert_eq!(hosts.there(), [] as [&str; 0]);
}

#[test]
fn a_release_host_is_asked_by_the_arena_and_its_archive_is_compared_there() {
    let hosts = Hosts::new("addr");
    // A mirror on the Arena's own disk stands for the release host.
    let mirror = hosts.scratch.path().join("there/mirror");
    fs::create_dir_all(&mirror).unwrap();
    fs::copy(hosts.archive(GOOD), mirror.join(file_of(GOOD))).unwrap();
    let mut release = hosts.releases[GOOD].clone();
    release.from = Origin::Address(format!("file://{}", text(&hosts.far.path("mirror"))));
    let exec = || Rc::new(hosts.far.clone());

    let wanted = Wanted::Version(version(GOOD));
    let mut wrong = release.clone();
    wrong.files[0].1.sha256 = "0".repeat(64);
    let refused = hosts.tool_over(exec(), Some(wrong)).install(&wanted);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(hosts.there(), [] as [&str; 0]);

    let done = hosts.tool_over(exec(), Some(release)).install(&wanted);
    assert_eq!(done, Ok(Installed::New(version(GOOD))));
}

// In pieces: whoever asks the daemon something waits for one of them.

/// Runs an upgrade piece by piece, and tells `each` after every one what
/// the piece was. Gives what came of it.
fn in_pieces(tools: &mut Tools, mut each: impl FnMut(&'static str)) -> Upgrade {
    let mut upgrading = tools.begin(&name(), None).unwrap();
    loop {
        let piece = upgrading.next();
        let over = tools.go_on(&mut upgrading, &nobody());
        each(piece);
        if over {
            return upgrading.into_done().remove(0).outcome;
        }
    }
}

#[test]
fn an_archive_goes_over_in_pieces_and_the_version_before_stays_in_use_meanwhile() {
    let hosts = Hosts::new("piece");
    hosts.upgrade(GOOD, &nobody());
    let mut tools = hosts.tools_over(Rc::new(hosts.far.clone()), OTHER);
    let mut seen = hosts.far.calls().len();
    let mut sends = 0;

    let outcome = in_pieces(&mut tools, |piece| {
        let calls = hosts.far.calls();
        let sent = calls[seen..].iter().filter(|call| call.stdin.is_some());
        let sent = sent.count();
        assert!(sent <= 1, "{sent} parts of the archive in one piece");
        if sent == 1 {
            // Nothing slow stands beside it.
            assert_eq!((piece, calls.len() - seen), ("install", 1));
        }
        sends += sent;
        if piece == "install" {
            assert_eq!(hosts.runs().as_deref(), Some("tool 1.1.0"));
        }
        seen = hosts.far.calls().len();
    });

    assert!(sends > 1, "the archive is larger than one piece");
    assert!(outcome.good(), "{outcome:?}");
    assert_eq!(hosts.runs().as_deref(), Some("tool 1.2.0"));
}

#[test]
fn an_arena_that_goes_away_while_an_archive_is_sent_keeps_its_version_and_is_asked_no_more() {
    let hosts = Hosts::new("gone");
    hosts.upgrade(GOOD, &nobody());
    let mut tools = hosts.tools_over(Rc::new(hosts.far.clone()), OTHER);
    let (before, mut installs) = (hosts.far.calls().len(), 0);

    let outcome = in_pieces(&mut tools, |piece| {
        installs += usize::from(piece == "install");
        let calls = hosts.far.calls();
        if calls[before..].iter().any(|call| call.stdin.is_some()) {
            hosts.far.away(true);
        }
    });

    assert!(
        matches!(
            outcome,
            Upgrade::Failed {
                step: "install",
                ..
            }
        ),
        "{outcome:?}"
    );
    // The one that made ready, the one that sent, and the one that found
    // nobody: no try after that.
    assert_eq!(installs, 3);
    hosts.far.away(false);
    assert_eq!(hosts.runs().as_deref(), Some("tool 1.1.0"));
    // What lies there of the first try is no part of the next.
    assert!(hosts.upgrade(OTHER, &nobody()).good());
    assert_eq!(hosts.there(), [GOOD, OTHER, "active", "before"]);
}

/// An Arena whose `curl` gets so many bytes in the time it is given.
struct Slow {
    far: FarArena,
    bin: String,
}

impl Slow {
    fn new(hosts: &Hosts, bytes: usize) -> Rc<Self> {
        let bin = hosts.scratch.path().join("there/bin");
        fs::create_dir_all(&bin).unwrap();
        // It knows of its arguments what a transfer that goes on needs.
        let script = format!(
            "#!/bin/sh\nset -eu\nto= on= time=\nwhile [ \"$1\" != -- ]; do\n\
             case $1 in --output) to=$2;; --continue-at) on=$2;; --max-time) time=$2;; esac\nshift\ndone\n\
             [ \"$on\" = - ] && [ -n \"$time\" ] && [ \"$time\" -le 40 ]\n\
             from=${{2#file://}}; have=0\nif [ -f \"$to\" ]; then have=$(($(wc -c <\"$to\"))); fi\n\
             touch \"$to\"\nif [ {bytes} -gt 0 ]; then tail -c +$((have + 1)) \"$from\" | head -c {bytes} >>\"$to\"; fi\n\
             [ $(($(wc -c <\"$to\"))) -eq $(($(wc -c <\"$from\"))) ] || exit 28\n"
        );
        fs::write(bin.join("curl"), script).unwrap();
        fs::set_permissions(bin.join("curl"), fs::Permissions::from_mode(0o755)).unwrap();
        Rc::new(Self {
            far: hosts.far.clone(),
            bin: text(&hosts.far.path("bin")),
        })
    }
}

impl ArenaExec for Slow {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let mut call = call.clone();
        let path = format!("{}:/usr/bin:/bin", self.bin);
        call.env.insert("PATH".to_owned(), path);
        self.far.run(arena, &call)
    }
}

/// The release of a version, on a mirror on the Arena's own disk.
fn mirrored(hosts: &Hosts, version: &str) -> Release {
    let mirror = hosts.scratch.path().join("there/mirror");
    fs::create_dir_all(&mirror).unwrap();
    fs::copy(hosts.archive(version), mirror.join(file_of(version))).unwrap();
    let mut release = hosts.releases[version].clone();
    release.from = Origin::Address(format!("file://{}", text(&hosts.far.path("mirror"))));
    release
}

#[test]
fn a_download_that_needs_longer_than_one_piece_goes_on_where_it_was() {
    let hosts = Hosts::new("slow");
    let release = mirrored(&hosts, GOOD);
    let size = fs::metadata(hosts.archive(GOOD)).unwrap().len();
    let slow = Slow::new(&hosts, 500_000);
    let mut tool = hosts.tool_over(slow, Some(release));
    let wanted = Wanted::Version(version(GOOD));
    let mut pieces = 0;

    let done = loop {
        pieces += 1;
        if let Some(done) = tool.install_piece(&wanted).unwrap() {
            break done;
        }
    };

    assert_eq!(done, Installed::New(version(GOOD)));
    // Making ready, the parts, and what is done with the whole.
    assert_eq!(pieces, 1 + size.div_ceil(500_000) + 1);
    assert_eq!(hosts.there(), [GOOD]);
}

#[test]
#[ignore = "full check: waits for seconds of real time"]
fn a_download_that_does_not_move_or_never_ends_is_given_up_on_and_leaves_nothing() {
    for (bytes, why) in [(0, "nothing more came"), (1000, "it is given up on")] {
        let hosts = Hosts::new("stuck");
        let release = mirrored(&hosts, GOOD);
        let mut tool = hosts.tool_over(Slow::new(&hosts, bytes), Some(release));

        let refused = tool.install(&Wanted::Version(version(GOOD)));

        assert!(
            matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains(why)),
            "{refused:?}"
        );
        assert_eq!(hosts.there(), [] as [&str; 0]);
    }
}

// What a person has to do.

#[test]
fn without_a_release_or_without_one_for_the_platform_a_person_is_told_what_to_do() {
    let hosts = Hosts::new("human");
    let exec = || Rc::new(hosts.far.clone());
    let told = |release: Option<Release>| {
        let mut tool = hosts.tool_over(exec(), release);
        let wanted = tool.available().unwrap();
        match tool.install(&wanted) {
            Ok(Installed::NotPossible { human }) => human,
            other => panic!("{other:?}"),
        }
    };

    let none = told(None);
    assert!(
        none.contains("[release.stand-in]") && none.contains("tools.toml"),
        "{none}"
    );
    let mut foreign = hosts.releases[GOOD].clone();
    foreign.files.clear();
    let other = told(Some(foreign));
    assert!(other.contains(&hosts.platform().to_string()), "{other}");
    assert_eq!(hosts.there(), [] as [&str; 0]);
}

#[test]
fn an_archive_without_one_of_the_programs_or_of_another_version_is_no_version() {
    let hosts = Hosts::new("odd");
    // The checksum is right and the content is not what was said.
    let mut release = hosts.releases[OTHER].clone();
    release.version = version("1.2.1");
    let mut tool = hosts.tool_over(Rc::new(hosts.far.clone()), Some(release));
    let refused = tool.install(&Wanted::Version(version("1.2.1")));
    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("1.2.0")),
        "{refused:?}"
    );

    let build = hosts.scratch.path().join("build-1.1.0/tool-1.1.0");
    fs::remove_file(build.join("bin/helper")).unwrap();
    let packed = Command::new("/usr/bin/tar")
        .arg("-czf")
        .arg(hosts.archive(GOOD))
        .arg("-C")
        .arg(&build)
        .arg("bin")
        .status()
        .unwrap();
    assert!(packed.success());
    let release = hosts.release_of(GOOD, &sum_of(&hosts.archive(GOOD)));
    let mut tool = hosts.tool_over(Rc::new(hosts.far.clone()), Some(release));
    let refused = tool.install(&Wanted::Version(version(GOOD)));
    assert!(
        matches!(&refused, Err(ToolError::Failed { reason }) if reason.contains("no helper")),
        "{refused:?}"
    );
    assert_eq!(hosts.there(), [] as [&str; 0]);
}

// The rules of a switch, on the other host.

#[test]
fn a_version_that_fails_its_check_there_is_not_taken_into_use_there() {
    let hosts = Hosts::new("bad");
    hosts.upgrade(GOOD, &nobody());

    let outcome = hosts.upgrade(BAD, &nobody());

    assert!(
        matches!(outcome, Upgrade::CheckFailed { .. }),
        "{outcome:?}"
    );
    assert_eq!(hosts.runs().as_deref(), Some("tool 1.1.0"));
    assert_eq!(hosts.tool(GOOD).installed(), Ok(Some(version(GOOD))));
}

#[test]
fn a_version_below_the_minimum_does_not_pass() {
    let hosts = Hosts::new("old");

    let outcome = hosts.upgrade(OLD, &nobody());

    let Upgrade::CheckFailed { failed, in_use, .. } = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(in_use, None);
    assert_eq!(failed.len(), 1, "{failed:?}");
    let why = failed[0].failure.clone().unwrap();
    assert!(
        why.contains("1.0 or newer") && why.contains("the helper"),
        "{why}"
    );
    assert_eq!(hosts.runs(), None);
}

#[test]
fn nothing_is_placed_while_a_session_runs_there_or_nobody_knows() {
    let hosts = Hosts::new("runs");
    hosts.upgrade(GOOD, &nobody());
    let before = everything(&hosts.scratch.path().join("there"));
    let running = Said(Ok(vec![Running {
        arena: arena(),
        session: "1:r4-assign:sentinel@widget/widget-1".parse().unwrap(),
    }]));

    let outcome = hosts.upgrade(OTHER, &running);
    assert!(
        matches!(outcome, Upgrade::SessionsRunning { .. }),
        "{outcome:?}"
    );
    let outcome = hosts.upgrade(OTHER, &Said(Err("it is away".to_owned())));
    assert!(
        matches!(outcome, Upgrade::SessionsUnknown { .. }),
        "{outcome:?}"
    );

    assert_eq!(everything(&hosts.scratch.path().join("there")), before);
    assert_eq!(hosts.runs().as_deref(), Some("tool 1.1.0"));
}

// A daemon that dies.

/// Where the daemon dies: before the n-th command, or in the middle of
/// its script, before one of its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Death {
    call: usize,
    line: Option<usize>,
}

struct Mortal {
    far: FarArena,
    death: Death,
    seen: RefCell<usize>,
}

impl ArenaExec for Mortal {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let now = *self.seen.borrow();
        *self.seen.borrow_mut() += 1;
        if now < self.death.call {
            return self.far.run(arena, call);
        }
        if let (true, Some(line)) = (now == self.death.call, self.death.line) {
            let mut call = call.clone();
            let mut lines: Vec<&str> = call.args[1].lines().collect();
            lines.insert(line, "kill -9 $$");
            call.args[1] = lines.join("\n");
            let _ = self.far.run(arena, &call);
        }
        // Nobody is left to hear it.
        Err(ExecError::BrokeOff {
            arena: arena.clone(),
            reason: "the daemon died".to_owned(),
        })
    }
}

/// The scripts that move something into its place.
fn moves(call: &Call) -> bool {
    call.args
        .get(1)
        .is_some_and(|script| script.contains("mv "))
}

fn die_and_repair(what: &str, prepared: &[&str], act: impl Fn(&Hosts, Rc<dyn ArenaExec>) + Sync) {
    let made = || {
        let hosts = Hosts::new(what);
        for version in prepared {
            assert!(hosts.upgrade(version, &nobody()).good());
        }
        hosts
    };
    // Once without a death, to learn which commands there are.
    let hosts = made();
    let start = hosts.far.calls().len();
    act(&hosts, Rc::new(hosts.far.clone()));
    let calls = hosts.far.calls()[start..].to_vec();
    let mut deaths = Vec::new();
    for (call, ran) in calls.iter().enumerate() {
        deaths.push(Death { call, line: None });
        if moves(ran) {
            let lines = ran.args[1].lines().count();
            deaths.extend((1..=lines).map(|line| Death {
                call,
                line: Some(line),
            }));
        }
    }
    assert!(deaths.iter().filter(|death| death.line.is_some()).count() > 15);

    // Every death is a story of its own. They are played side by side, each
    // lane on two hosts of its own.
    const SIDE_BY_SIDE: usize = 8;
    std::thread::scope(|scope| {
        for lane in 0..SIDE_BY_SIDE {
            let deaths = deaths.iter().copied().skip(lane).step_by(SIDE_BY_SIDE);
            let (made, act) = (&made, &act);
            scope.spawn(move || die_each(&made(), deaths, act));
        }
    });
}

/// Every one of these deaths from the same start, and what is left of it.
fn die_each(
    hosts: &Hosts,
    deaths: impl Iterator<Item = Death>,
    act: impl Fn(&Hosts, Rc<dyn ArenaExec>),
) {
    let there = hosts.scratch.path().join("there/home/work");
    let kept = hosts.scratch.path().join("kept");
    let copy = |from: &Path, to: &Path| {
        let _ = fs::remove_dir_all(to);
        let copied = Command::new("/bin/cp").arg("-R").arg(from).arg(to).status();
        assert!(copied.unwrap().success());
    };
    copy(&there, &kept);
    for death in deaths {
        copy(&kept, &there);
        let mortal = Mortal {
            far: hosts.far.clone(),
            death,
            seen: RefCell::new(0),
        };
        act(hosts, Rc::new(mortal));

        // What the sessions would run is whole, and passed its check.
        let runs = hosts
            .runs()
            .unwrap_or_else(|| panic!("nothing runs: {death:?}"));
        assert!(
            ["tool 1.1.0", "tool 1.2.0"].contains(&runs.as_str()),
            "{runs}: {death:?}"
        );
        // And the next daemon brings it to its end.
        let outcome = hosts.upgrade(OTHER, &nobody());
        assert!(outcome.good(), "{outcome:?}: {death:?}");
        assert_eq!(hosts.runs().as_deref(), Some("tool 1.2.0"), "{death:?}");
        let installed = hosts.tool(OTHER).installed();
        assert_eq!(installed, Ok(Some(version(OTHER))), "{death:?}");
        let left: Vec<String> = hosts.there();
        assert!(
            left.iter().all(|name| !name.starts_with(".staging")),
            "{left:?}: {death:?}"
        );
        assert!(left.contains(&GOOD.to_owned()), "{left:?}: {death:?}");
    }
}

#[test]
fn a_daemon_that_dies_at_any_point_of_an_upgrade_leaves_a_checked_version_in_use() {
    die_and_repair("die", &[GOOD], |hosts, exec| {
        let mut tools = hosts.tools_over(exec, OTHER);
        let _ = tools.upgrade(&name(), None, &nobody());
    });
}

#[test]
fn a_daemon_that_dies_at_any_point_of_going_back_leaves_a_checked_version_in_use() {
    die_and_repair("dieb", &[GOOD, OTHER], |hosts, exec| {
        let mut tools = hosts.tools_over(exec, OTHER);
        let _ = tools.rollback(&name(), None, &nobody());
    });
}
