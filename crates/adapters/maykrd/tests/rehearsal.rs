//! The dress rehearsal: a real `maykrd` process and the real `maykr`, the
//! real work store tool, a private mux server, real git over https against
//! a stand-in for the hosted forge that asks for a token (`forge`), the
//! real mint, the local gate, and a stand-in program in place of
//! the model that plays its role with the real `maykr` and `git` commands.
//! Everything lives in a throwaway directory.
//!
//! It runs only when asked: `MAYKR_REHEARSAL=1`, with the work store tool
//! named by `MAYKR_TEST_BD`. `sh scripts/rehearsal.sh` does both.
//! `MAYKR_TEST_REX=skip` leaves it out. `MAYKR_TEST_WT=<absolute path>`
//! makes the worktrees with that tool; without it they are plain git's.
//! `MAYKR_REHEARSAL_KEEP=1` keeps the directory for a look afterwards.

mod browser;
mod forge;
mod stage;

use std::time::{Duration, Instant};

use ratatui::crossterm::event::KeyCode;

use browser::Browser;
use stage::{Play, Stage, skipped};

/// The measure of "how many store-tool processes at once" counts what it
/// says. This runs with every check, rehearsal or not.
#[test]
fn spans_that_lie_over_one_another_are_counted_and_spans_that_touch_are_not() {
    assert_eq!(stage::peak(&[]), 0);
    assert_eq!(stage::peak(&[(0, 10), (10, 20), (20, 30)]), 1);
    assert_eq!(stage::peak(&[(0, 10), (9, 20)]), 2);
    assert_eq!(stage::peak(&[(0, 100), (10, 20), (15, 30), (40, 50)]), 3);
}

/// Scenario 1: from an idea to a closed Mission, with the daemon killed
/// once on the way.
#[test]
fn scenario_1_from_an_idea_to_a_closed_mission_with_the_daemon_killed_on_the_way() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("one", Play::One);
    // The first token a session gets is dead when it comes.
    stage.forge.next_token_is_dead();
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    // A second Project that cannot be opened: it has no configuration.
    // The daemon says so, here and at every start, and goes on with the
    // other one.
    assert_eq!(slayer.ask(&["project", "add", "broken"]), None);

    // 1. The Slayer has an idea and says go on it.
    let idea = slayer.ok(&["create", "idea", "A widget for the briefing"]);
    let idea = stage::text(&idea["bead"]);
    slayer.steer("go", &idea);

    // 2. The planner asks; the question waits in the Inbox.
    let decision = stage.wait(
        "the planner's question in the Inbox",
        Duration::from_secs(120),
        || {
            let inbox = slayer.ok(&["inbox"]);
            let items = inbox["items"].as_array().cloned().unwrap_or_default();
            let asked = items.iter().find(|item| item["kind"] == "decision")?;
            assert_eq!(asked["about"], idea);
            assert_eq!(asked["asked_by"], "pm@widget");
            Some(stage::text(&asked["bead"]))
        },
    );

    // 3. The Slayer answers; the planner writes the plan.
    slayer.ok(&["answer", &decision, "--option", "One"]);
    let mission = stage.wait("the plan of the planner", Duration::from_secs(120), || {
        let notes = slayer.ok(&["notify", "list"]);
        let items = notes["items"].as_array().cloned().unwrap_or_default();
        let plan = items.iter().find_map(|item| {
            let text = item["text"].as_str()?;
            text.strip_prefix("pm@widget: The plan is the Mission ")
        })?;
        Some(plan.trim_end_matches('.').to_owned())
    });
    let tasks = slayer.below(&mission);
    assert_eq!(tasks.len(), 3, "three tasks below the Mission");
    stage.wait(
        "the planner's session to end",
        Duration::from_secs(60),
        || (stage.sessions_reported("pm@widget") >= 2).then_some(()),
    );

    // 4. The Slayer says go on the Mission. The coordinating role assigns
    //    the tasks; the Sentinels build. In the middle of it the daemon
    //    is killed, and started again a moment later.
    slayer.steer("go", &mission);
    stage.wait(
        "the first Sentinel to start",
        Duration::from_secs(120),
        || {
            stage
                .standin()
                .iter()
                .any(|line| line.seat.starts_with("sentinel@") && line.what.starts_with("started"))
                .then_some(())
        },
    );
    stage.kill_daemon();
    std::thread::sleep(Duration::from_millis(1500));
    stage.start_daemon();
    assert_eq!(stage.logged("note: the project broken is not available"), 1);
    assert!(stage.logged("beat project broken: not beaten") >= 1);

    // 5. The Mission closes by itself.
    stage.wait("the Mission to be closed", Duration::from_secs(420), || {
        (slayer.ok(&["show", &mission])["state"] == "closed").then_some(())
    });

    // The daemon backed the work up by itself, and shipped it. Where files
    // are in memory the Mission may be closed while the copy is on its way.
    let said = stage.wait("a backup at the target", Duration::from_secs(60), || {
        let (copies, said) = stage.backup_of("widget");
        (copies >= 1 && said.contains("ok")).then_some(said)
    });
    assert!(!said.contains("never"), "maykrd check says: {said}");

    // Every task landed, and landed once.
    let main = stage.main_line();
    for task in &tasks {
        assert_eq!(slayer.ok(&["show", task])["state"], "closed", "{task}");
        let commits = main
            .iter()
            .filter(|subject| **subject == format!("Do {task}"))
            .count();
        assert_eq!(
            commits, 1,
            "the work of {task} is on the main line once: {main:#?}"
        );
        assert_eq!(stage.landings(&slayer, task), 1, "one landing of {task}");
    }
    // The task that waited for another was built after that one landed.
    let at = |task: &str| {
        main.iter()
            .position(|subject| *subject == format!("Do {task}"))
    };
    let (model, wiring) = (&tasks[0], &tasks[2]);
    assert!(at(wiring) < at(model), "newest first: {main:#?}");

    // A Sentinel that was thanked was woken again with its head still
    // waiting to land, and reported a plain "done": the bead stayed open
    // for the landing, which is what the count above shows. The engine
    // promises no such order: the coordinating role of the play waits for
    // it before it lands.
    let again = "woken again after the work was handed in";
    assert!(
        stage.standin().iter().any(|line| line.what == again),
        "no Sentinel was woken by late mail before its landing"
    );
    let waited = |line: &&stage::Line| line.what.ends_with(" sessions ended before its landing");
    for line in stage.standin().iter().filter(waited) {
        assert!(
            !line.what.contains(": 0 ") && !line.what.contains(": 1 "),
            "{}",
            line.what
        );
    }

    // The real code on the way: tokens and shims, the question of git's
    // shim before a commit and a push, hints, pointers.
    let log = stage.standin();
    let said = |what: &str| log.iter().filter(|line| line.what.contains(what)).count();
    assert_eq!(said(" commit -m Do "), 3, "three commits through the shim");
    assert!(
        said("git push origin HEAD -> 0") >= 3,
        "three pushes through the shim"
    );
    assert!(
        stage.calls("may_work") >= 6,
        "the shim of git asked the daemon before each"
    );
    assert!(
        said("stderr of maykr: hint: ") > 0,
        "a session was given a hint"
    );
    assert!(
        said("typed: ") > 0 && said("Run exactly this, ") > 0,
        "a pointer was typed to a session"
    );
    stage.every_session_has_its_guard();
    stage.every_report_was_answered(1);
    stage.the_forge_was_pushed_to_with_tokens(&tasks);
    stage.every_worktree_was_set_up_once();
    stage.the_worktrees_of_the_tasks_go(&tasks);
    stage.no_secret_in_any_output(3);

    stage
        .report("Scenario 1 (three tasks, one waits for another; maykrd killed once with kill -9)");
    stage.stop_daemon();
    stage.close_the_forge();
    stage.no_secret_of_the_forge_is_anywhere();
}

/// A Project's hook nobody approved, and one that never ends. Only the
/// worktree tool runs hooks.
#[test]
fn hooks_are_refused_by_name_and_given_up_on() {
    if let Some(why) = skipped().or_else(stage::no_worktree_tool) {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("hooks", Play::One);
    stage.start_daemon();
    let slayer = stage.login();
    stage.hooks_are_refused_and_given_up_on(&slayer);
    // One session, and the login.
    stage.no_secret_in_any_output(2);
    stage.stop_daemon();
    stage.close_the_forge();
}

/// Scenario 10, as far as one host allows: the coordinating role in one
/// Arena, the Sentinel in a second one with its own mux server, and the
/// daemon reached over TCP. The second Arena is declared as another host:
/// it is reached by commands alone, those of its mux too, through a
/// stand-in for `ssh` that runs them in another home, with programs of its
/// own under other paths. The daemon trusts its host, as at the first
/// install: the Slayer does not log in, and over TCP nobody is the Slayer.
/// Unproven here: the wire, a second user, a second system and its clock,
/// the private network, and an account's own mux server.
#[test]
fn scenario_10_two_arenas_on_one_host() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    scenario_10(Stage::new("ten", Play::Ten));
}

/// The same with the worktrees of plain git, which the adapter of the forge
/// makes and removes: on the daemon's host for the one role, over the way to
/// the other Arena for the other. Nothing else differs without the tool, so
/// no other scene is played twice.
#[test]
fn scenario_10_with_the_worktrees_of_plain_git() {
    if let Some(why) = skipped().or_else(stage::no_worktree_tool) {
        return maykr_testkit::not_run(&why);
    }
    scenario_10(Stage::with_plain_git("ten-git", Play::Ten));
}

fn scenario_10(mut stage: Stage) {
    // The first token a session gets is dead when it comes.
    stage.forge.next_token_is_dead();
    stage.start_daemon();
    let slayer = stage.slayer();
    slayer.ok(&["project", "add", "widget"]);
    stage.a_stranger_on_the_network_is_nobody();
    stage.the_check_reaches_the_daemon_from_there();
    let idle = stage.commands_of_a_beat();

    let mission = stage::text(&slayer.ok(&["create", "epic", "Ship the widget"])["bead"]);
    let task = slayer.ok(&["create", "task", "Add the model", "--parent", &mission]);
    let task = stage::text(&task["bead"]);
    // 1. The coordinating role, on ganymede, assigns the task.
    slayer.steer("go", &mission);
    let sentinel = format!("sentinel@widget/{task}");
    stage.wait("the Sentinel's brief", Duration::from_secs(120), || {
        let log = stage.standin();
        let mut log = log.iter().filter(|line| line.seat == sentinel);
        log.any(|line| line.what.starts_with("brief "))
            .then_some(())
    });
    stage.the_sentinel_lives_on_the_second_arena();
    let in_work = stage.commands_of_a_beat();
    println!(
        "rehearsal: one beat sends to the second arena {idle} commands when nothing is in hand, \
         and {in_work} with a session in work there"
    );
    // 2.-8. The Sentinel starts on triton, asks by post, is answered by
    //    post, commits, pushes and reports; the gate checks on the
    //    daemon's clone; the head lands.
    stage.wait("the Mission to be closed", Duration::from_secs(420), || {
        (slayer.ok(&["show", &mission])["state"] == "closed").then_some(())
    });

    let main = stage.main_line();
    let commits = main
        .iter()
        .filter(|subject| **subject == format!("Do {task}"))
        .count();
    assert_eq!(commits, 1, "{main:#?}");
    assert_eq!(stage.landings(&slayer, &task), 1);
    let log = stage.standin();
    let of = |seat: &str, what: &str| {
        log.iter()
            .filter(|line| line.seat == seat && line.what.contains(what))
            .count()
    };
    // The Sentinel worked in the second Arena's directory and reached the
    // daemon over TCP; the coordinating role in the first, over the socket.
    let triton = stage.arena_work("triton");
    let ganymede = stage.arena_work("ganymede");
    assert_eq!(
        of(&sentinel, &format!("started in {}", triton.display())),
        1,
        "{log:#?}"
    );
    assert_eq!(of(&sentinel, "daemon=tcp"), 1);
    assert!(of("uac@widget", &format!("started in {}", ganymede.display())) >= 1);
    assert!(of("uac@widget", "daemon=unix") >= 1);
    // The question went by post and the answer came back by post, typed
    // into the Sentinel's session as a pointer through the second server.
    assert_eq!(
        of(&sentinel, "typed: "),
        of(&sentinel, "Run exactly this, ")
    );
    assert!(
        of(&sentinel, "Run exactly this, ") >= 1,
        "the answer was pointed to"
    );
    assert_eq!(of(&sentinel, "answered by post: 1 mail"), 1);
    // Each session ran in the mux server of its Arena: a session has the
    // home of the server that started it.
    assert_eq!(
        of(
            &sentinel,
            &format!("home={}", stage.server_home("triton").display())
        ),
        1
    );
    assert!(
        of(
            "uac@widget",
            &format!("home={}", stage.server_home("ganymede").display())
        ) >= 1
    );
    stage.second_arena_is_apart();
    stage.every_session_has_its_guard();
    stage.every_report_was_answered(0);
    let tasks = [task];
    stage.the_forge_was_pushed_to_with_tokens(&tasks);
    stage.every_worktree_was_set_up_once();
    stage.the_worktrees_of_the_tasks_go(&tasks);
    stage.no_secret_in_any_output(3);

    stage.report(
        "Scenario 10 (two Arenas on one host: two mux servers, two clones, TCP to the daemon)",
    );
    stage.stop_daemon();
    stage.close_the_forge();
    stage.no_secret_of_the_forge_is_anywhere();
}

/// The HUD is there because the daemon is: one, whatever happens to the
/// daemon; the version that is installed after a `q`; and none any more when
/// the configuration says so.
#[test]
fn a_hud_stands_on_the_daemons_host_and_a_new_version_of_it_comes_up_after_q() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let minute = Duration::from_secs(60);
    let mut stage = Stage::new("hud", Play::One);
    let program = stage.a_hud_stands();
    stage.start_daemon();
    let shows = |stage: &Stage, what: &str| {
        stage.wait(what, minute, || {
            let huds = stage.standing_huds("");
            assert!(huds.len() <= 1, "{huds:#?}");
            huds.first()?.contains(what).then_some(())
        });
    };
    shows(&stage, "Projects");
    assert!(stage.standing_huds("")[0].starts_with("hud\n"));
    // It is no session of a role: nothing of it is in the daemon's lists.
    assert!(stage.tabs().is_empty());
    let (code, said) = stage.daemon_says(&["check"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("ok,standing hud,runs as the tab"), "{said}");
    // No app is connected to this server, so nothing can show it.
    let (code, said) = stage.daemon_says(&["hud"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("no app showed the standing HUD"), "{said}");

    // A new version is installed: it says so, and waits for the `q`.
    stage.install_hud(&program);
    shows(&stage, "a new version is there: q starts it");
    stage.standing_huds("q");
    let quit = Instant::now();
    stage.wait("the new version", minute, || {
        let huds = stage.standing_huds("");
        let screen = huds.first()?;
        (screen.contains("Projects") && !screen.contains("a new version")).then_some(())
    });
    println!(
        "rehearsal: the new version was there after {:?}",
        quit.elapsed()
    );

    // The daemon dies, and the next one finds what is there.
    stage.kill_daemon();
    assert_eq!(stage.standing_huds("").len(), 1);
    stage.start_daemon();
    std::thread::sleep(Duration::from_secs(12));
    assert_eq!(stage.standing_huds("").len(), 1);
    assert_eq!(stage.logged("the standing HUD is started"), 1);

    stage.no_hud_stands();
    stage.wait("the HUD to be gone", minute, || {
        stage.standing_huds("").is_empty().then_some(())
    });
    stage.stop_daemon();
    stage.close_the_forge();
}

/// How many lines of the sessions of a seat begin so.
fn said(stage: &Stage, seat: &str, what: &str) -> usize {
    let log = stage.standin();
    let said = log.iter().filter(|line| line.seat == seat);
    said.filter(|line| line.what.starts_with(what)).count()
}

/// A repository becomes a Project the whole way: a clone with an old store
/// in the home of the Arena, the look from the shell, the box "New Project"
/// in the browser, the onboarding session the daemon opens in that clone,
/// the stand-in doing what `maykr guide onboard` says with the real `maykr`,
/// `git` and old tool behind its shims, the Project there with its old
/// beads, the session gone with nothing left, and the UAC of the new
/// Project opened after it.
#[test]
fn the_slayer_brings_a_repository_in_and_its_onboarding_session_does_the_rest() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("newcomer", Play::One);
    let clone = stage.a_clone_with_an_old_store("depot", "dp", 3);
    let main_before = stage.git_in(&clone, &["rev-parse", "main"]);
    stage.start_daemon();
    let slayer = stage.login();
    // The session holds no seat and gets no token: it is the Slayer by
    // their login on the device it runs on, as an agent opened by hand is.
    stage.the_slayer_is_logged_in_where_the_sessions_run();
    slayer.ok(&["project", "add", "widget"]);
    let seat = "onboard@dp";
    let minutes = |n: u64| Duration::from_secs(n * 60);

    // 1. The look, from the shell: what would be opened, and nothing is.
    let look = slayer.ok(&["onboard", "open", "~/src/depot"]);
    assert_eq!(look["type"], "onboarding_preview", "{look}");
    assert_eq!(look["key"], "dp", "{look}");
    assert_eq!(look["remote"], "origin", "{look}");
    assert_eq!(look["address"], stage.forge.address("depot"), "{look}");
    assert_eq!(look["base"], "main", "{look}");
    assert_eq!(look["checkout"], clone.display().to_string(), "{look}");
    assert_eq!(look["old_store"]["prefix"], "dp", "{look}");
    assert!(look.get("problems").is_none(), "{look}");
    assert_eq!(stage.calls("onboard_open"), 0);
    // A path with nothing in it is said, and so is a key that is taken.
    let (code, no) = slayer.refused(&["onboard", "open", "~/src/nothing"]);
    assert_eq!(code, 1, "{no}");
    assert!(no.contains("there is no"), "{no}");
    let taken = slayer.ok(&["onboard", "open", "~/src/depot", "--key", "widget"]);
    let problems = taken["problems"].to_string();
    assert!(
        problems.contains("there is a Project widget already"),
        "{taken}"
    );

    // 2. The box in the browser: the path, what the daemon found, and `y`.
    let mut browser = Browser::open(stage.client_env());
    browser.wait(&stage, "No Briefing is written yet", minutes(1));
    browser.press('n');
    for letter in "~/src/depot".chars() {
        browser.press(letter);
    }
    let found = browser.key(KeyCode::Enter);
    for part in [
        "what the ids of the old beads begin with",
        "/stand--in/depot.git",
        "‹ bring them ›",
        "as the checkout says",
        "Shall the onboarding session be opened?",
    ] {
        assert!(found.contains(part), "no {part:?}:\n{found}");
    }
    assert_eq!(stage.calls("onboard_open"), 0, "opened without a yes");
    assert!(stage.standin().is_empty() && stage.tabs().is_empty());
    assert!(stage.kept_of_onboarding().is_empty());
    let open = browser.press('y');
    assert!(
        open.contains("The onboarding session of dp is open."),
        "{open}"
    );
    assert!(open.contains("maykr onboard close dp"), "{open}");
    browser.key(KeyCode::Esc);

    // 3. The session follows the guide to its last step, which ends it.
    stage.wait("the onboarding session to end itself", minutes(3), || {
        (said(&stage, seat, "ends the session with its last step") == 1).then_some(())
    });
    let of = |what: &str| said(&stage, seat, what);
    // It works in the clone itself, with no token, and its guard answers.
    assert_eq!(of(&format!("started in {} ", clone.display())), 1);
    assert_eq!(of("an onboarding session: it holds no seat"), 1);
    assert_eq!(of("it was given a token"), 0);
    assert_eq!(of("its git was given the credentials of a seat"), 0);
    assert_eq!(
        of("the guard opens the checkout no further than any place"),
        1
    );
    assert_eq!(of("permission mode bypassPermissions"), 1);
    // The preview, then the Project and its old beads in one apply. The old
    // tool was found behind the shims: three beads were read.
    assert_eq!(of("the preview of dp misses [\"check\"]"), 1);
    assert_eq!(
        of("the preview with the check: 2 open and 1 closed old beads"),
        1
    );
    let declared = "the Project dp is declared: created true, 2 open and 1 closed old beads";
    assert_eq!(of(declared), 1);
    assert_eq!(of("committed the word to agents on maykr-onboarding"), 1);
    assert_eq!(of("wrote the status card"), 1);
    assert_eq!(of("was not stopped by its last step"), 0);

    // 4. The Project is there, with its old beads and its status card.
    let depot = slayer.on("dp");
    let old = depot.ok(&["list", "--label", "adopted", "--state", "open"]);
    let old = old["beads"].as_array().expect("beads");
    let mut titles: Vec<String> = old.iter().map(|bead| stage::text(&bead["title"])).collect();
    titles.sort();
    assert_eq!(titles, ["Old bead 2", "Old bead 3"]);
    let card = depot.ok(&["briefing"]);
    assert!(
        card.to_string()
            .contains("The depot is in maykr with its old beads"),
        "{card}"
    );
    // The repository: the word to agents is changed on a branch of its
    // own, the main line is as it was, and nothing was pushed.
    let word = stage.git_in(&clone, &["show", "maykr-onboarding:AGENTS.md"]);
    assert!(
        word.contains("`maykr ready`") && !word.contains("bd "),
        "{word}"
    );
    assert_eq!(stage.git_in(&clone, &["rev-parse", "main"]), main_before);
    let pushed = stage.forge.updates();
    let pushed: Vec<_> = pushed
        .iter()
        .filter(|update| update.repository == "depot")
        .collect();
    assert!(pushed.is_empty(), "{pushed:#?}");

    // 5. Of the session nothing is left: no tab, no program, no record, no
    //    file, and no line among the sessions.
    stage.wait(
        "nothing to be left of the onboarding session",
        minutes(1),
        || {
            let gone = !stage.plays(seat) && stage.tabs().is_empty();
            (gone && stage.kept_of_onboarding().is_empty()).then_some(())
        },
    );
    let sessions = slayer.ok(&["session", "list"]);
    assert!(!sessions.to_string().contains("onboard@dp"), "{sessions}");
    // Its key is free again: a look proposes no session to go to, and says
    // that the Project is there.
    let again = slayer.ok(&["onboard", "open", "~/src/depot"]);
    assert!(again["open"].is_null(), "{again}");
    assert!(
        again["problems"]
            .to_string()
            .contains("there is a Project dp already")
    );

    // 6. `o` and `y` open the UAC of the new Project.
    browser.opens_in("dp");
    let open = browser.press('y');
    assert!(open.contains("uac of dp is open."), "{open}");
    stage.wait(
        "the UAC of the new Project to see what waits",
        minutes(1),
        || (said(&stage, "uac@dp", "0 summons wait for the seat") == 1).then_some(()),
    );
    assert_eq!(stage.tabs(), ["dp/uac"]);
    stage.every_session_has_its_guard();

    stage.stop_daemon();
    stage.close_the_forge();
}
