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

use std::time::Duration;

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
        println!("rehearsal skipped: {why}");
        return;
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

    // The daemon backed the work up by itself, and shipped it.
    let (copies, said) = stage.backup_of("widget");
    assert!(copies >= 1, "no backup was shipped: {said}");
    assert!(
        said.contains("ok") && !said.contains("never"),
        "maykrd check says: {said}"
    );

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
        said("typed: ") > 0 && said("Fetch its brief: ") > 0,
        "a pointer was typed to a session"
    );
    stage.every_report_was_answered(1);
    stage.the_forge_was_pushed_to_with_tokens(&tasks);
    stage.every_worktree_was_set_up_once();
    stage.the_worktrees_of_the_tasks_go(&tasks);
    stage.hooks_are_refused_and_given_up_on(&slayer);
    stage.no_secret_in_any_output();

    stage
        .report("Scenario 1 (three tasks, one waits for another; maykrd killed once with kill -9)");
    stage.stop_daemon();
    stage.close_the_forge();
    stage.no_secret_of_the_forge_is_anywhere();
}

/// Nobody looks into the Inbox: the planner's question rings the Slayer,
/// who answers with the command the ring brings. A script stands for the
/// program that rings.
#[test]
fn a_question_nobody_answers_rings_the_phone() {
    if let Some(why) = skipped() {
        println!("rehearsal skipped: {why}");
        return;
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
        println!("rehearsal skipped: {why}");
        return;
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
        println!("rehearsal skipped: {why}");
        return;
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

    // 1. `u` says what it does and asks nothing of the daemon; `y` opens
    //    the session, and the answer names what to switch to.
    let mut browser = Browser::open(stage.client_env());
    browser.wait(&stage, "No Briefing is written yet", minutes(1));
    let review = browser.press('u');
    assert!(review.contains("Open a session of the UAC in widget"));
    assert!(review.contains("Shall it be opened?"), "{review}");
    assert_eq!(stage.calls("seat_open"), 0);
    let open = browser.press('y');
    assert!(open.contains("The UAC of widget is open."), "{open}");
    assert!(open.contains("started with yolo"), "{open}");
    // Asked once more, at the shell: the same session, and none is started.
    let again = slayer.ok(&["seat", "open"]);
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
        println!("rehearsal skipped: {why}");
        return;
    }
    let mut stage = Stage::new("ten", Play::Ten);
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
    assert_eq!(of(&sentinel, "typed: "), of(&sentinel, "Fetch its brief: "));
    assert!(
        of(&sentinel, "Fetch its brief: ") >= 1,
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
        println!("rehearsal skipped: {why}");
        return;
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
    stage.every_report_was_answered(0);
    // Nor did it run a hook a second time in the worktree it had begun.
    stage.every_worktree_was_set_up_once();
    stage.no_secret_in_any_output();
    stage.report("An Arena stops answering in the middle of a start and comes back");
    stage.stop_daemon();
    stage.close_the_forge();
    stage.no_secret_of_the_forge_is_anywhere();
}
