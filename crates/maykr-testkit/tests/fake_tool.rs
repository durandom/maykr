//! The in-memory tool passes the contract of the Tool facade, and gives a
//! test the handles a real tool has no verbs for.

use maykr_core::{
    ArenaExec, ArenaName, Backup, BackupError, Call, ExecError, Installed, Tool, ToolVersion,
    Wanted,
};
use maykr_testkit::{FakeArenaExec, FakeBackup, FakeTool, FakeToolBench, StepLog, ran_failed};

maykr_testkit::tool_contract!(|| Box::new(FakeToolBench::new()));

fn version(text: &str) -> ToolVersion {
    text.parse().expect("a tool version")
}

#[test]
fn a_tool_that_only_knows_the_newest_says_which_once_it_is_on_disk() {
    let mut tool = FakeTool::new();
    tool.offer_newest(&version("2.0"));
    assert_eq!(tool.available(), Ok(Wanted::Newest));

    let installed = tool.install(&Wanted::Newest);

    assert_eq!(installed, Ok(Installed::New(version("2.0"))));
    assert_eq!(
        tool.install(&Wanted::Newest),
        Ok(Installed::AlreadyThere(version("2.0")))
    );
}

#[test]
fn a_tool_a_person_installs_says_what_to_do_and_can_still_be_checked() {
    let mut tool = FakeTool::new();
    tool.human_only("Install the app from its maker's site.");
    let wanted = Wanted::Version(version("3.1"));

    let refused = tool.install(&wanted).expect("an answer");

    let Installed::NotPossible { human } = refused else {
        panic!("the daemon cannot install it: {refused:?}");
    };
    assert_eq!(human, "Install the app from its maker's site.");
    assert_eq!(tool.on_disk(), []);

    // The person does it. Now it is there, can be checked and taken into use.
    tool.put(&version("3.1"));
    assert_eq!(tool.available(), Ok(wanted.clone()));
    assert_eq!(
        tool.install(&wanted),
        Ok(Installed::AlreadyThere(version("3.1")))
    );
    assert!(tool.check(&version("3.1")).expect("a report").passed());
    assert_eq!(tool.activate(&version("3.1")), Ok(()));
    assert_eq!(tool.installed(), Ok(Some(version("3.1"))));
}

#[test]
fn tools_and_backups_that_share_a_log_tell_what_came_first() {
    let log = StepLog::new();
    let mut tool = FakeTool::new().logging(&log);
    let mut backup = FakeBackup::new().logging(&log);
    tool.offer(&version("1.1"));

    tool.install(&Wanted::Version(version("1.1"))).unwrap();
    tool.check(&version("1.1")).unwrap();
    let copy = backup.take().unwrap();
    backup.verify(&copy).unwrap();
    tool.activate(&version("1.1")).unwrap();

    assert_eq!(
        log.steps(),
        [
            "install 1.1",
            "check 1.1",
            "backup",
            "restore backup-1",
            "activate 1.1"
        ]
    );
    assert_eq!(backup.verified(), ["backup-1"]);
}

#[test]
fn a_backup_can_be_made_to_fail_at_either_step() {
    let mut backup = FakeBackup::new();
    backup.fail_to_restore();
    let copy = backup.take().expect("a copy");
    assert!(matches!(
        backup.verify(&copy),
        Err(BackupError::NotRestorable { .. })
    ));
    assert_eq!(backup.verified(), Vec::<String>::new());

    backup.fail_to_copy();
    assert!(matches!(backup.take(), Err(BackupError::Failed { .. })));
    assert_eq!(backup.taken(), 1);
}

#[test]
fn a_fake_arena_keeps_every_command_and_answers_as_scripted() {
    let exec = FakeArenaExec::new();
    let triton: ArenaName = "triton".parse().unwrap();
    let call = Call::sh("uname -s", &[] as &[&str]).env("LANG", "C");
    assert!(exec.run(&triton, &call).expect("it ran").ok());

    exec.answering(|_, call| ran_failed(3, &format!("no {}", call.program)));
    let failed = exec
        .run(&triton, &Call::new("/usr/bin/false", &["x"]))
        .unwrap();

    assert_eq!(failed.code, Some(3));
    assert_eq!(failed.said(), "no /usr/bin/false");
    let calls = exec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1.program, "/bin/sh");
    assert_eq!(calls[0].1.args, ["-c", "uname -s", "sh"]);
    assert_eq!(calls[0].1.env["LANG"], "C");

    exec.make_unreachable(&triton);
    assert!(matches!(
        exec.run(&triton, &call),
        Err(ExecError::Unreachable { .. })
    ));
    assert_eq!(exec.calls().len(), 2);
}
