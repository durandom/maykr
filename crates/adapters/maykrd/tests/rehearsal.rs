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
    stage.no_secret_in_any_output();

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
    stage.no_secret_in_any_output();
    stage.stop_daemon();
    stage.close_the_forge();
}

/// Nobody looks into the Inbox: the planner's question rings the Slayer,
/// who answers with the command the ring brings. A script stands for the
/// program that rings.
#[test]
fn a_question_nobody_answers_rings_the_phone() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("phone", Play::One);
    stage.gives_the_slayer_a_phone();
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    let idea = slayer.ok(&["create", "idea", "A widget for the briefing"]);
    slayer.steer("go", &stage::text(&idea["bead"]));

    let minutes = |n: u64| Duration::from_secs(n * 60);
    let ring = stage.wait("the phone to ring", minutes(5), || stage.rung().pop());
    let (title, text) = ring.split_once('\n').expect("a title and a text");
    let decision = title.strip_prefix("A decision waits: ").expect(title);
    let command = format!("maykr answer {decision} --project widget --option One");
    assert_eq!(
        text,
        format!(
            "{decision}: One Mission or two?\n1. One\n2. Two\nRecommended: One\n\
             Asked by pm@widget.\n\n{command}\n"
        )
    );

    stage.the_slayer_types(&command);
    assert_eq!(slayer.ok(&["show", decision])["state"], "closed");
    stage.wait("the planner to go on", minutes(2), || {
        (stage.sessions_reported("pm@widget") >= 2).then_some(())
    });
    assert_eq!(stage.rung().len(), 1);
    let rang = format!(" bell: rang for {decision} of project widget");
    assert_eq!(stage.logged(&rang), 1);

    stage.stop_daemon();
    stage.close_the_forge();
}

/// The Slayer steers one Mission from the browser alone (`PLAN.md`, step
/// 12): its state and data layer, over the socket of the real daemon and
/// with the login of the device. Only the idea and the Project are made at
/// the shell: the browser makes none.
#[test]
fn the_slayer_steers_one_mission_from_the_browser() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("hud", Play::One);
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    let idea = slayer.ok(&["create", "idea", "A widget for the briefing"]);
    let idea = stage::text(&idea["bead"]);

    // 1. The one Project is open, and the idea gets its go.
    let mut browser = Browser::open(stage.client_env());
    let screen = browser.wait(&stage, "A widget for the briefing", Duration::from_secs(30));
    assert!(screen.contains("No Briefing is written yet"), "{screen}");
    browser.select(&idea);
    browser.go();

    // 2. The planner's question arrives, and is answered there.
    let minutes = |n: u64| Duration::from_secs(n * 60);
    browser.press('i');
    browser.wait(&stage, "decision", minutes(2));
    let choice = browser.press('a');
    assert!(choice.contains("One"), "{choice}");
    browser.key(KeyCode::Home);
    let review = browser.key(KeyCode::Enter);
    assert!(review.contains("Answer: One"), "{review}");
    let done = browser.press('y');
    assert!(done.contains("is answered"), "{done}");

    // 3. The plan arrives, and its Mission gets its go.
    let told = "The plan is the Mission ";
    let screen = browser.wait(&stage, told, minutes(2));
    let mission = &screen[screen.find(told).unwrap() + told.len()..];
    let mission = mission.split(['.', ' ']).next().unwrap().to_owned();
    browser.select(&mission);
    browser.go();

    // 4. The Mission closes while the browser shows it.
    browser.key(KeyCode::Enter);
    browser.wait(&stage, "✓ closed · epic", minutes(7));
    let tasks = slayer.below(&mission);
    assert_eq!(tasks.len(), 3);
    for task in &tasks {
        assert_eq!(slayer.ok(&["show", task])["state"], "closed", "{task}");
        assert_eq!(stage.landings(&slayer, task), 1, "one landing of {task}");
    }

    // 5. The daemon goes: nothing of all this is shown any more.
    stage.stop_daemon();
    let screen = browser.wait(&stage, "The daemon cannot be reached", minutes(1));
    assert!(!screen.contains(&mission), "{screen}");
    stage.close_the_forge();
}

/// The Slayer has a session of the coordinating role opened from the
/// browser. The real daemon starts it through the real mux in the mode the
/// shipped role file names, types what comes for the seat into its empty
/// input box, and lets it be after its reports, also when it was killed
/// and started again in between. It ends when the Slayer leaves the seat,
/// and the session the daemon then starts for the next mail runs as every
/// session of its own does.
#[test]
fn the_slayer_opens_the_uac_from_the_browser_and_mail_reaches_it() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("open", Play::One);
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    let seat = "uac@widget";
    let minutes = |n: u64| Duration::from_secs(n * 60);
    // How many lines of the sessions of the seat begin so.
    let of = |stage: &Stage, what: &str| {
        let log = stage.standin();
        let said = log.iter().filter(|line| line.seat == seat);
        said.filter(|line| line.what.starts_with(what)).count()
    };

    // 1. `o` says what would be opened and opens nothing; `y` opens the
    //    session, and the answer says where it is.
    let mut browser = Browser::open(stage.client_env());
    browser.wait(&stage, "No Briefing is written yet", minutes(1));
    let review = browser.press('o');
    assert!(review.contains("Open a session in widget"), "{review}");
    assert!(review.contains("Shall it be opened?"), "{review}");
    assert_eq!(stage.calls("seat_open"), 0);
    let open = browser.press('y');
    assert!(open.contains("uac of widget is open."), "{open}");
    assert!(open.contains("started with yolo"), "{open}");
    // Asked once more, at the shell: the same session, and none is started.
    let again = slayer.ok(&["open", "uac"]);
    assert!(again.get("started").is_none(), "{again}");
    let id = stage::text(&again["summon"]);
    assert!(id.ends_with(":opened:uac@widget"), "{id}");
    assert!(open.contains(&format!("{seat}  ({id})")), "{open}");

    // 2. The daemon started it through the mux, told that the Slayer
    //    opened it, with the checks of its harness off as the shipped role
    //    file says. It saw what waits for its seat: nothing.
    stage.wait("the opened session to see what waits", minutes(1), || {
        (of(&stage, "0 summons wait for the seat") == 1).then_some(())
    });
    assert_eq!(of(&stage, "started in "), 1);
    assert_eq!(of(&stage, "the Slayer opened this session"), 1);
    assert_eq!(of(&stage, "permission mode bypassPermissions"), 1);

    // 3. Mail for the seat is typed into its empty input box as a pointer
    //    and fetched there.
    slayer.ok(&["post", seat, "Where does the widget stand?"]);
    stage.wait("the mail to be handled in the session", minutes(2), || {
        (of(&stage, "saw the answer to its report") == 1).then_some(())
    });
    assert_eq!(of(&stage, "fetched its brief: 1 mail"), 1);

    // 4. Its report ended neither the session nor the seat, and a daemon
    //    that is killed and started again finds both as they were. Long
    //    after the daemon stops a session of its own, the next mail goes
    //    into it too.
    stage.kill_daemon();
    stage.start_daemon();
    std::thread::sleep(Duration::from_secs(8));
    assert!(stage.plays(seat), "it was stopped after its report");
    slayer.ok(&["post", seat, "And its view?"]);
    stage.wait("the next mail to be handled there too", minutes(2), || {
        (of(&stage, "saw the answer to its report") == 2).then_some(())
    });
    assert_eq!(of(&stage, "fetched its brief: 1 mail"), 2);
    assert_eq!(of(&stage, "started in "), 1, "one session for all of it");
    // Every brief told it what it never does, whatever its harness lets it.
    let briefs = of(&stage, "maykr brief");
    assert!(briefs >= 3, "what waits, and two briefs: {briefs}");
    let reminded = of(&stage, "stderr of maykr: hint: this session never steers");
    assert_eq!(reminded, briefs);

    // 5. The Slayer leaves the seat: the daemon stops the program.
    let left = slayer.ok(&["seat", "leave", seat]);
    assert_eq!(left["stops"], true, "{left}");
    stage.wait("the opened session to be stopped", minutes(1), || {
        (!stage.plays(seat)).then_some(())
    });

    // 6. The next mail finds the seat free. The daemon starts a session of
    //    its own, and that one never runs with the checks off.
    slayer.ok(&["post", seat, "And the wiring?"]);
    stage.wait(
        "a session of the daemon for the next mail",
        minutes(2),
        || (stage.sessions_reported(seat) == 3).then_some(()),
    );
    assert_eq!(of(&stage, "started in "), 2);
    assert_eq!(of(&stage, "the Slayer opened this session"), 1);
    assert_eq!(of(&stage, "permission mode bypassPermissions"), 1);
    assert_eq!(of(&stage, "permission mode dontAsk"), 1);
    stage.every_session_has_its_guard();
    stage.every_report_was_answered(0);
    stage.no_secret_in_any_output();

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
    stage.no_secret_in_any_output();

    stage.report(
        "Scenario 10 (two Arenas on one host: two mux servers, two clones, TCP to the daemon)",
    );
    stage.stop_daemon();
    stage.close_the_forge();
    stage.no_secret_of_the_forge_is_anywhere();
}

/// The second Arena stops answering in the middle of the first start on
/// it, and comes back minutes later. Its way hangs, as that of a host that
/// is gone does: no command comes back until it is given up on.
#[test]
fn an_arena_that_stops_answering_in_the_middle_holds_up_nobody() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("away", Play::Ten);
    stage.start_daemon();
    let slayer = stage.slayer();
    slayer.ok(&["project", "add", "widget"]);
    let minutes = |n: u64| Duration::from_secs(60 * n);
    let mission = |title: &str| {
        let mission = stage::text(&slayer.ok(&["create", "epic", title])["bead"]);
        let task = slayer.ok(&["create", "task", "Its one task", "--parent", &mission]);
        (mission, stage::text(&task["bead"]))
    };
    let started = |task: &str| {
        let seat = format!("sentinel@widget/{task}");
        let log = stage.standin();
        let mut started = log.iter().filter(|line| line.seat == seat);
        started.any(|line| line.what.starts_with("started in "))
    };

    let (first, first_task) = mission("The first Mission");
    // The clone is made, and the worktree of the seat is next.
    stage.triton_leaves_when(&stage.arena_work("triton").join("widget/clone"));
    slayer.steer("go", &first);
    // While the daemon finds out, everybody who asks is answered: `ok`
    // panics when a call is given up on.
    stage.wait("triton to be known as away", minutes(5), || {
        slayer.ok(&["show", &first_task]);
        (stage.logged("arena triton: it does not answer") > 0).then_some(())
    });
    // The command it was lost in, and one question. Not one per command.
    let hung = stage.hung();
    assert!((1..=2).contains(&hung), "{hung} commands hung");
    assert!(!started(&first_task));

    // The work of the other Arena goes on: a second Mission is taken up by
    // the coordinating role there, which assigns its task.
    let (second, second_task) = mission("The second Mission");
    slayer.steer("go", &second);
    stage.wait("the work on ganymede to go on", minutes(3), || {
        let assigned = slayer.ok(&["show", &second_task])["assigned"].to_string();
        assigned.contains("sentinel@widget").then_some(())
    });

    // The Slayer hears of it, once.
    let notices = || {
        let inbox = slayer.ok(&["inbox"]).to_string();
        inbox.matches("The arena triton does not answer").count()
    };
    stage.wait("the Slayer to be told", minutes(4), || {
        (notices() > 0).then_some(())
    });
    assert!(stage.triton_is_away() && !started(&first_task) && !started(&second_task));
    println!("rehearsal: {} commands hung until then", stage.hung());
    assert!(stage.hung() <= 6, "{} commands hung", stage.hung());

    // It is back, and everything that waited for it is done.
    stage.triton_returns();
    stage.wait("both Missions to be closed", minutes(8), || {
        let closed = |mission| slayer.ok(&["show", mission])["state"] == "closed";
        (closed(&first) && closed(&second)).then_some(())
    });
    assert!(stage.logged("it answers again") >= 1);
    assert_eq!(notices(), 1, "told more than once");
    for task in [&first_task, &second_task] {
        let subject = format!("Do {task}");
        let main = stage.main_line();
        let commits = main.iter().filter(|line| **line == subject).count();
        assert_eq!(commits, 1, "{main:#?}");
        assert_eq!(stage.landings(&slayer, task), 1);
        let seat = format!("sentinel@widget/{task}");
        let log = stage.standin();
        let starts = log
            .iter()
            .filter(|line| line.seat == seat && line.what.starts_with("started in "));
        assert_eq!(starts.count(), 1, "one session for {task}");
    }
    // No start left a second token beside the one of its session.
    let tokens = stage.tokens_on_triton();
    assert!(tokens.iter().all(|name| name == "token"), "{tokens:?}");
    stage.every_session_has_its_guard();
    stage.every_report_was_answered(0);
    // Nor did it run a hook a second time in the worktree it had begun.
    stage.every_worktree_was_set_up_once();
    stage.no_secret_in_any_output();
    stage.report("An Arena stops answering in the middle of a start and comes back");
    stage.stop_daemon();
    stage.close_the_forge();
    stage.no_secret_of_the_forge_is_anywhere();
}

/// How many lines of the sessions of a seat begin so.
fn said(stage: &Stage, seat: &str, what: &str) -> usize {
    let log = stage.standin();
    let said = log.iter().filter(|line| line.seat == seat);
    said.filter(|line| line.what.starts_with(what)).count()
}

/// In a session the Slayer opened, with the checks of its harness off, a
/// command that destroys is refused. The program in it is the stand-in: it
/// takes the words out of the settings of its session and runs them with the
/// question the real program asks. So this proves that the words are there,
/// before every command and to block on a failure, and that they answer as
/// they must. That the real program runs them and obeys is proven by nothing
/// here: `real.rs` of its adapter asks it, when somebody lets it.
///
/// Then the guard's tool goes away. The session that runs is told no for
/// everything, and no other starts.
#[test]
fn a_command_that_destroys_is_refused_in_an_opened_session_without_checks() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("guard", Play::One);
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    let (uac, pm) = ("uac@widget", "pm@widget");

    let open = slayer.ok(&["open", "uac", "--yolo", "on"]);
    assert_eq!(open["started"]["yolo"], true, "{open}");
    stage.wait(
        "the opened session to see what waits",
        Duration::from_secs(60),
        || (said(&stage, uac, "0 summons wait for the seat") == 1).then_some(()),
    );
    assert_eq!(said(&stage, uac, "permission mode bypassPermissions"), 1);
    stage.every_session_has_its_guard();
    // The no says which rule it is, and what to do instead.
    let log = stage.standin();
    let no = log
        .iter()
        .find(|line| line.what.contains("git reset --hard"));
    let no = &no.expect("it asked").what;
    assert!(no.contains("core.git:reset-hard"), "{no}");
    assert!(no.contains("maykr ask"), "{no}");

    // Without the tool nothing starts, and the reason reaches the Slayer.
    let words = stage.guard_words("widget");
    stage.takes_the_guard_away();
    let (_, refused) = slayer.refused(&["open", "pm"]);
    assert!(refused.contains("without a guard"), "{refused}");
    assert_eq!(said(&stage, pm, "started in "), 0);
    // The one that runs gets a no for everything.
    let (code, answer) = stage::ask_guard(&words, "git status");
    assert_eq!(code, Some(2), "{answer}");
    assert!(answer.contains("the guard did not answer"), "{answer}");
    assert!(stage.plays(uac));

    assert_eq!(slayer.ok(&["seat", "leave", uac])["stops"], true);
    stage.wait("nothing to be left of it", Duration::from_secs(60), || {
        (!stage.plays(uac)).then_some(())
    });
    stage.stop_daemon();
    stage.close_the_forge();
}

/// The Slayer chooses in the browser: another role than the first, and
/// other than its file says whether the checks of the harness are off.
/// What stood on the screen is what starts, and it counts for that one
/// session. He sees the sessions of every Project in one list and goes to
/// one, from there and from the shell. No app is connected on the stage, so
/// he is told where the session is, and that is no failure.
#[test]
fn the_slayer_chooses_whom_to_open_and_goes_from_one_session_to_another() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("choose", Play::One);
    stage.has_another_project("gadget");
    // One session is where no session of the other Project can be: a list
    // that asks the Arenas of one Project alone would lack it.
    stage.the_planner_has_its_own_arena("workshop");
    // The home was set up before all this: what `docs/port/tabs.md` tells a
    // person to do with it is done.
    stage.is_brought_over_from_before();
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    let gadget = slayer.on("gadget");
    gadget.ok(&["project", "add", "gadget"]);
    let (uac, pm) = ("uac@widget", "pm@widget");
    let minutes = |n: u64| Duration::from_secs(n * 60);

    // 1. The shell lists what can be opened, and says no with a way on: to
    //    the words of before, to a role with a seat per bead, to a harness
    //    this daemon does not have. Nothing was started by any of it.
    let offered = slayer.ok(&["open"]);
    let offers = offered["openings"].as_array().expect("openings");
    let offers: Vec<_> = offers
        .iter()
        .map(|offer| (offer["seat"].as_str().unwrap(), offer["yolo"] == true))
        .collect();
    assert_eq!(offers, [(uac, true), (pm, false)], "{offered}");
    let (code, no) = slayer.refused(&["seat", "open"]);
    assert_eq!(code, 2, "{no}");
    assert!(no.contains("Run `maykr open uac`"), "{no}");
    let (code, no) = slayer.refused(&["open", "sentinel"]);
    assert_eq!(code, 1, "{no}");
    assert!(no.contains("opened by hand there: pm, uac"), "{no}");
    let (code, no) = slayer.refused(&["open", "uac", "--harness", "codex"]);
    assert_eq!(code, 1, "{no}");
    assert!(no.contains("can be opened on claude"), "{no}");
    assert!(stage.standin().is_empty() && stage.tabs().is_empty());

    // 2. In the browser: the PM with yolo, which its file does not propose,
    //    and the UAC without, which its file does.
    let mut browser = Browser::open(stage.client_env());
    browser.wait(&stage, "gadget", minutes(1));
    let asked = stage.calls("seat_open");
    browser.opens_in("widget");
    let box_ = browser.key(KeyCode::Right);
    assert!(
        box_.contains("‹ pm ›") && box_.contains("‹ off ›"),
        "{box_}"
    );
    assert!(box_.contains("the only one that may run it"), "{box_}");
    browser.key(KeyCode::Down);
    browser.key(KeyCode::Down);
    let box_ = browser.key(KeyCode::Right);
    assert!(box_.contains("‹ on ›"), "{box_}");
    assert_eq!(stage.calls("seat_open"), asked, "opened without a yes");
    let open = browser.press('y');
    assert!(open.contains("pm of widget is open."), "{open}");
    assert!(
        open.contains("started with yolo, on the harness claude"),
        "{open}"
    );
    assert!(
        open.contains("the tab `pm` in the session `widget`"),
        "{open}"
    );
    let foot = browser.key(KeyCode::Esc);
    let says =
        "pm of widget is open (claude, yolo on, works alone) · not shown: no app is connected";
    assert!(foot.contains(says), "{foot}");

    browser.opens_in("widget");
    browser.key(KeyCode::Down);
    browser.key(KeyCode::Down);
    let box_ = browser.key(KeyCode::Right);
    assert!(
        box_.contains("‹ uac ›") && box_.contains("‹ off ›"),
        "{box_}"
    );
    // The role file of an old home does not say that it is talked with.
    assert!(box_.contains("it works alone, and asks on beads"), "{box_}");
    browser.key(KeyCode::Down);
    let box_ = browser.key(KeyCode::Right);
    assert!(box_.contains("it asks you at its window"), "{box_}");
    let open = browser.press('y');
    assert!(open.contains("uac of widget is open."), "{open}");
    assert!(open.contains("started without yolo"), "{open}");
    browser.key(KeyCode::Esc);
    let there = gadget.ok(&["open", "uac"]);
    assert_eq!(there["started"]["yolo"], true, "{there}");

    // What started is what was chosen, each in a tab of its Project's
    // session. The proposal is as it was.
    stage.wait("the opened sessions to see what waits", minutes(1), || {
        let sits = |seat| said(&stage, seat, "0 summons wait for the seat") == 1;
        (sits(uac) && sits(pm) && sits("uac@gadget")).then_some(())
    });
    for (seat, mode) in [
        (pm, "permission mode bypassPermissions"),
        (uac, "permission mode default"),
        ("uac@gadget", "permission mode bypassPermissions"),
    ] {
        assert_eq!(said(&stage, seat, "started in "), 1, "{seat}");
        assert_eq!(said(&stage, seat, mode), 1, "{seat}");
    }
    assert_eq!(stage.tabs(), ["gadget/uac", "widget/pm", "widget/uac"]);
    assert_eq!(slayer.ok(&["open"]), offered);

    // 3. All of them are in one list. Enter asks to go to the one of the
    //    line, and the shell does the same.
    let list = browser.press('S');
    let rows: Vec<&str> = list
        .lines()
        .filter(|l| l.contains("ganymede") || l.contains("workshop"))
        .collect();
    let of = |project: &str, role: &str| {
        let is = |row: &&str| row.split_whitespace().skip(1).take(2).eq([project, role]);
        let at = rows.iter().position(is);
        at.unwrap_or_else(|| panic!("no line of {role} of {project}:\n{list}"))
    };
    assert_eq!(rows.len(), 3, "{list}");
    of("widget", "uac");
    of("widget", "pm");
    let line = of("gadget", "uac");
    browser.key(KeyCode::Home);
    for _ in 0..line {
        browser.key(KeyCode::Down);
    }
    assert_eq!(stage.calls("session_switch"), 0);
    let went = browser.key(KeyCode::Enter);
    let says = "uac of gadget · not shown: no app is connected to the mux of ganymede";
    assert!(went.contains(says), "{went}");
    assert_eq!(stage.calls("session_switch"), 1);
    let went = slayer.ok(&["session", "switch", pm]);
    assert_eq!(went["seat"], pm, "{went}");
    assert_eq!(went["shown"]["is"], "no", "{went}");
    assert_eq!(
        went["shown"]["why"],
        "no app is connected to the mux of workshop"
    );
    assert_eq!(stage.calls("session_switch"), 2);

    // 4. He leaves both seats: the sessions are stopped, and nothing of
    //    them is left, no tab and no directory.
    assert_eq!(stage.session_directories("widget").len(), 2);
    for seat in [uac, pm] {
        assert_eq!(slayer.ok(&["seat", "leave", seat])["stops"], true);
    }
    stage.wait("nothing to be left of the two", minutes(1), || {
        let gone = !stage.plays(uac) && !stage.plays(pm);
        (gone && stage.session_directories("widget").is_empty()).then_some(())
    });
    assert_eq!(stage.tabs(), ["gadget/uac"]);

    // 5. Mail for the free seat: the daemon starts a session by itself, and
    //    what the Slayer chose for his own does not count for it. While it
    //    is at work he opens the role: nothing is started, he is taken to
    //    the one that runs, and is told that it does not stay.
    stage.sessions_hold_their_report();
    slayer.ok(&["post", pm, "Is the plan up to date?"]);
    stage.wait("a session of the daemon's own", minutes(1), || {
        (said(&stage, pm, "brief ") == 1).then_some(())
    });
    assert_eq!(said(&stage, pm, "permission mode dontAsk"), 1);
    assert_eq!(said(&stage, pm, "the Slayer opened this session"), 1);
    browser.opens_in("widget");
    browser.key(KeyCode::Right);
    let open = browser.press('y');
    assert!(open.contains("pm of widget was open already"), "{open}");
    assert!(open.contains("until it reports"), "{open}");
    let foot = browser.key(KeyCode::Esc);
    let says = "pm of widget was open already, and ends with its report · not shown";
    assert!(foot.contains(says), "{foot}");
    let again = slayer.ok(&["open", "pm", "--yolo", "on"]);
    assert!(again.get("started").is_none(), "{again}");
    assert_eq!(again["stays"], false, "{again}");
    assert!(stage.plays(pm));
    assert_eq!(said(&stage, pm, "started in "), 2, "it was started twice");
    assert_eq!(stage.tabs(), ["gadget/uac", "widget/pm"]);

    // It reports, and ends as every session of the daemon's does.
    stage.sessions_report();
    stage.wait("nothing to be left of it either", minutes(1), || {
        let ended = said(&stage, pm, "saw the answer to its report") == 1 && !stage.plays(pm);
        (ended && stage.session_directories("widget").is_empty()).then_some(())
    });
    assert_eq!(said(&stage, pm, "started in "), 2);
    stage.every_session_has_its_guard();
    stage.every_report_was_answered(0);
    stage.no_secret_in_any_output();

    stage.stop_daemon();
    stage.close_the_forge();
}

/// A person closes the tab of a session in an app. The mux hides it then
/// and lets its program run on, for the close can be undone. So the seat
/// gets no other session, by the daemon or by hand, until the time is over
/// in which it may run on.
#[test]
fn a_tab_a_person_closes_leaves_its_seat_empty_until_nothing_can_run_on() {
    if let Some(why) = skipped() {
        return maykr_testkit::not_run(&why);
    }
    let mut stage = Stage::new("closed", Play::One);
    stage.start_daemon();
    let slayer = stage.login();
    slayer.ok(&["project", "add", "widget"]);
    let seat = "uac@widget";
    let minutes = |n: u64| Duration::from_secs(n * 60);
    // Long enough for some beats of the daemon.
    let beats = || std::thread::sleep(Duration::from_secs(4));

    slayer.ok(&["open", "uac"]);
    stage.wait("the opened session to see what waits", minutes(1), || {
        (said(&stage, seat, "0 summons wait for the seat") == 1).then_some(())
    });
    assert_eq!(stage.tabs(), ["widget/uac"]);

    // 1. The tab is gone, the program works on, and the daemon misses it.
    //    Mail waits, and the Slayer who opens the role is told why not.
    let app = stage.a_person_closes_the_tab_of(seat);
    assert!(stage.tabs().is_empty());
    stage.wait("the daemon to miss the session", minutes(1), || {
        stage.is_missed(seat).then_some(())
    });
    slayer.ok(&["post", seat, "Where does the widget stand?"]);
    beats();
    assert!(stage.plays(seat), "the mux did not keep the program");
    let nothing_starts = |stage: &Stage| {
        assert_eq!(said(stage, seat, "started in "), 1, "it was started twice");
        let (code, no) = slayer.refused(&["open", "uac"]);
        assert_eq!(code, 1, "{no}");
        assert!(no.contains("is gone from the arena ganymede"), "{no}");
        assert!(stage.tabs().is_empty());
    };
    nothing_starts(&stage);

    // 2. A minute later, for a daemon that was started again, it is so
    //    still. And when the clock of the host jumps ahead by more than the
    //    whole time: no more of it has passed for the mux than before.
    stage.is_missed_for(seat, Duration::from_secs(60));
    beats();
    nothing_starts(&stage);
    stage.the_clock_jumps_ahead(Duration::from_secs(600));
    nothing_starts(&stage);
    assert!(stage.plays(seat));
    // The mux lets go of the program, and tells nobody.
    drop(app);
    stage.wait("the mux to end the program", minutes(1), || {
        (!stage.plays(seat)).then_some(())
    });
    beats();
    nothing_starts(&stage);

    // 3. The last ten seconds pass for a daemon that runs: it finds by itself
    //    that the time is over, and not because it was started again. Then the
    //    seat is free, and the mail brings a session of the daemon's own. Of
    //    the closed one nothing is left.
    let began = Instant::now();
    stage.is_missed_for(seat, Duration::from_secs(80));
    stage.wait("a second session", minutes(2), || {
        (said(&stage, seat, "started in ") == 2).then_some(())
    });
    assert!(began.elapsed() >= Duration::from_secs(10), "too early");
    stage.wait("a session for the mail", minutes(2), || {
        (stage.sessions_reported(seat) == 1).then_some(())
    });
    assert_eq!(said(&stage, seat, "started in "), 2);
    assert_eq!(said(&stage, seat, "the Slayer opened this session"), 1);
    stage.wait("nothing to be left of either", minutes(1), || {
        let gone = !stage.plays(seat) && stage.tabs().is_empty();
        (gone && stage.session_directories("widget").is_empty()).then_some(())
    });
    assert_eq!(said(&stage, seat, "started in "), 2);
    stage.every_session_has_its_guard();
    stage.every_report_was_answered(0);

    stage.stop_daemon();
    stage.close_the_forge();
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
