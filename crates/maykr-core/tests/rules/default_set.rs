//! The default rule set: every rule has a case in which it fires and a case
//! in which it stays silent.

use std::collections::BTreeSet;

use maykr_core::rule::{DEFAULT_RULES, MatchContext, Outcome, RuleSet, WhyNot};
use maykr_core::{
    Actor, ActorKind, Bead, BeadKind, BeadState, Change, ChangeKind, InboxKind, LandingResult,
    Reaction, ReactionName, Report, SessionEnd, Verdict, WaitingOn,
};

use crate::{
    HEAD, agent, bead, change, comment_to, context, done, every_kind_of_change, label_added, owned,
    parsed, rule_set, verdict,
};

const SENTINEL: &str = "sentinel@maykr/maykr-12";

/// The ids of the default set, in the order of the file.
const IDS: [&str; 23] = [
    "r1",
    "r2",
    "r3",
    "r4-comment",
    "r4-assign",
    "r5",
    "r6",
    "r7",
    "r7-seat",
    "r8-gate-red",
    "r8-conflict",
    "r9",
    "r11",
    "landing-refused",
    "ready-assigned",
    "ready-unassigned",
    "wait-over",
    "gave-up",
    "nothing-to-land",
    "silent",
    "alarm",
    "gate",
    "landing",
];

/// One change on one bead in one context.
struct Scene {
    change: Change,
    bead: Bead,
    context: MatchContext,
}

fn scene(actor: Actor, what: ChangeKind, bead: Bead) -> Scene {
    Scene {
        change: change(actor, what),
        bead,
        context: context(),
    }
}

impl Scene {
    fn without_go(mut self) -> Self {
        self.context.go = false;
        self
    }

    fn not_ready(mut self) -> Self {
        self.context.ready = false;
        self
    }

    fn held(mut self) -> Self {
        self.context.hold = true;
        self
    }

    fn after(mut self, rule: &str, attempts: u32) -> Self {
        self.context.attempts.insert(parsed(rule), attempts);
        self
    }

    /// What the rule `id` of the default set makes of the scene.
    fn outcome(&self, id: &str) -> Outcome {
        let explanation = RuleSet::default_set().explain(&self.change, &self.bead, &self.context);
        let rule = explanation
            .rules
            .iter()
            .find(|rule| rule.rule.as_str() == id)
            .unwrap_or_else(|| panic!("the default set has no rule {id}"));
        rule.outcome.clone()
    }

    fn reactions(&self) -> Vec<Reaction> {
        RuleSet::default_set().match_change(&self.change, &self.bead, &self.context)
    }
}

/// The summon the rule `id` gives: its own reason, as the file has it.
fn woken(seat: &str, id: &str) -> Reaction {
    let set = RuleSet::default_set();
    let rule = set
        .rules()
        .iter()
        .find(|rule| rule.id.as_str() == id)
        .unwrap_or_else(|| panic!("the default set has no rule {id}"));
    Reaction::Summon {
        seat: parsed(seat),
        rule: parsed(id),
        reason: rule.reason.clone().expect("a summon has a reason"),
    }
}

fn notice() -> Reaction {
    Reaction::NotifySlayer {
        bead: parsed("maykr-12"),
        kind: InboxKind::Notice,
    }
}

fn task() -> Bead {
    bead(BeadKind::Task)
}

fn owned_task() -> Bead {
    owned(task(), SENTINEL)
}

fn go_applied() -> ChangeKind {
    label_added("steer:go")
}

fn hold_cleared() -> ChangeKind {
    ChangeKind::LabelRemoved {
        label: "steer:hold".to_owned(),
    }
}

fn assigned() -> ChangeKind {
    ChangeKind::Assigned {
        seat: parsed(SENTINEL),
    }
}

fn answered() -> ChangeKind {
    ChangeKind::FieldSet {
        field: "metadata.answer".to_owned(),
        before: None,
        after: Some("approve".to_owned()),
    }
}

/// The pager's incident rings: for the first time, or again.
fn rang() -> ChangeKind {
    ChangeKind::FieldSet {
        field: "metadata.alarm.rang".to_owned(),
        before: None,
        after: Some("2026-12-24T20:11:05Z".to_owned()),
    }
}

/// A decision asked by the coordinating role.
fn decision() -> Bead {
    let mut decision = bead(BeadKind::Decision);
    decision
        .metadata
        .insert("reply-to".to_owned(), "uac@maykr".to_owned());
    decision
}

fn crashed() -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/maykr-12"),
        end: SessionEnd::Crashed,
    }
}

/// The session of a seat ended without a report.
fn crashed_of(seat: &str) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: parsed(seat),
        end: SessionEnd::Crashed,
    }
}

fn waiting() -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: parsed("sentinel@maykr/maykr-12"),
        end: SessionEnd::Reported {
            report: Report::Waiting {
                on: WaitingOn::Slayer,
            },
        },
    }
}

/// The session of a seat ended with the report "gave up".
fn gave_up_of(seat: &str) -> ChangeKind {
    ChangeKind::SessionEnded {
        seat: parsed(seat),
        end: SessionEnd::Reported {
            report: Report::GaveUp {
                reason: "The test host is gone.".to_owned(),
            },
        },
    }
}

fn landing(result: LandingResult) -> ChangeKind {
    ChangeKind::LandingResult { result }
}

/// The task, assigned to its Sentinel seat.
fn assigned_task() -> Bead {
    let mut task = task();
    task.assigned = Some(parsed(SENTINEL));
    task
}

fn landed() -> ChangeKind {
    landing(LandingResult::Landed {
        commit: parsed(HEAD),
    })
}

/// Per rule: a scene in which it fires, and the reaction it gives.
fn firing() -> Vec<(&'static str, Scene, Reaction)> {
    let uac = || agent("uac@maykr");
    vec![
        (
            "r1",
            scene(Actor::Slayer, go_applied(), bead(BeadKind::Idea)),
            woken("pm@maykr", "r1"),
        ),
        (
            "r2",
            scene(
                Actor::Slayer,
                comment_to(None),
                owned(bead(BeadKind::Idea), "pm@maykr"),
            ),
            woken("pm@maykr", "r2"),
        ),
        (
            "r3",
            scene(Actor::Slayer, go_applied(), bead(BeadKind::Epic)),
            woken("uac@maykr", "r3"),
        ),
        (
            "r4-comment",
            scene(agent(SENTINEL), comment_to(Some("uac@maykr")), owned_task()),
            woken("uac@maykr", "r4-comment"),
        ),
        (
            "r4-assign",
            scene(uac(), assigned(), task()),
            woken(SENTINEL, "r4-assign"),
        ),
        (
            "r5",
            scene(Actor::Slayer, answered(), decision()),
            woken("uac@maykr", "r5"),
        ),
        (
            "r6",
            scene(Actor::Slayer, hold_cleared(), owned_task()),
            woken(SENTINEL, "r6"),
        ),
        (
            "r7",
            scene(Actor::Daemon, crashed(), owned_task()),
            woken(SENTINEL, "r7"),
        ),
        (
            "r7-seat",
            scene(
                Actor::Daemon,
                crashed_of("pm@maykr"),
                bead(BeadKind::Tracker),
            ),
            woken("pm@maykr", "r7-seat"),
        ),
        (
            "r8-gate-red",
            scene(Actor::Daemon, verdict(Verdict::Red), owned_task()),
            woken(SENTINEL, "r8-gate-red"),
        ),
        (
            "r8-conflict",
            scene(
                Actor::Daemon,
                landing(LandingResult::Conflict),
                owned_task(),
            ),
            woken(SENTINEL, "r8-conflict"),
        ),
        (
            "r9",
            scene(Actor::Daemon, landed(), task()),
            woken("uac@maykr", "r9"),
        ),
        (
            "r11",
            scene(Actor::Daemon, ChangeKind::LeaseExpired, owned_task()),
            notice(),
        ),
        (
            "gate",
            scene(Actor::Daemon, done(Some(HEAD)), owned_task()),
            Reaction::RunGate {
                bead: parsed("maykr-12"),
                head: parsed(HEAD),
            },
        ),
        (
            "landing",
            scene(Actor::Daemon, verdict(Verdict::Green), owned_task()),
            woken("uac@maykr", "landing"),
        ),
        (
            "landing-refused",
            scene(Actor::Daemon, landing(LandingResult::Refused), owned_task()),
            notice(),
        ),
        (
            "ready-assigned",
            scene(Actor::Daemon, ChangeKind::BecameReady, assigned_task()),
            woken(SENTINEL, "ready-assigned"),
        ),
        (
            "ready-unassigned",
            scene(Actor::Daemon, ChangeKind::BecameReady, task()),
            woken("uac@maykr", "ready-unassigned"),
        ),
        (
            "wait-over",
            scene(Actor::Daemon, ChangeKind::BecameReady, owned_task()),
            woken(SENTINEL, "wait-over"),
        ),
        (
            "gave-up",
            scene(Actor::Daemon, gave_up_of(SENTINEL), owned_task()),
            woken("uac@maykr", "gave-up"),
        ),
        (
            "nothing-to-land",
            scene(Actor::Daemon, done(None), owned_task()),
            woken("uac@maykr", "nothing-to-land"),
        ),
        (
            "silent",
            scene(Actor::Daemon, ChangeKind::TimerFired, owned_task()),
            woken("uac@maykr", "silent"),
        ),
        // Nobody said go on what broke outside.
        (
            "alarm",
            scene(Actor::Daemon, rang(), bead(BeadKind::Bug)).without_go(),
            woken("uac@maykr", "alarm"),
        ),
    ]
}

/// Per rule: a scene close to the firing one in which it stays silent, and why.
fn silent() -> Vec<(&'static str, Scene, WhyNot)> {
    let uac = || agent("uac@maykr");
    vec![
        // The label is there, but go is not in effect.
        (
            "r1",
            scene(Actor::Slayer, go_applied(), bead(BeadKind::Idea)).without_go(),
            WhyNot::NoGo,
        ),
        // Nobody owns the bead: there is nobody to hear the comment.
        (
            "r2",
            scene(Actor::Slayer, comment_to(None), bead(BeadKind::Idea)),
            WhyNot::NotOwned,
        ),
        // An idea is planned, not built.
        (
            "r3",
            scene(Actor::Slayer, go_applied(), bead(BeadKind::Idea)),
            WhyNot::BeadKind {
                kind: BeadKind::Idea,
            },
        ),
        // An agent's comment to nobody wakes nobody.
        (
            "r4-comment",
            scene(agent(SENTINEL), comment_to(None), owned_task()),
            WhyNot::OtherChange,
        ),
        // The bead still waits for another one.
        (
            "r4-assign",
            scene(uac(), assigned(), task()).not_ready(),
            WhyNot::NotReady,
        ),
        // Only the Slayer answers a decision.
        (
            "r5",
            scene(uac(), answered(), decision()),
            WhyNot::ActorKind {
                actor: ActorKind::Agent,
            },
        ),
        // Nobody was working on it.
        (
            "r6",
            scene(Actor::Slayer, hold_cleared(), task()),
            WhyNot::NotOwned,
        ),
        // The session said it waits: that is no crash.
        (
            "r7",
            scene(Actor::Daemon, waiting(), owned_task()),
            WhyNot::OtherChange,
        ),
        // The crash of a seat that owns its bead is R7's.
        (
            "r7-seat",
            scene(Actor::Daemon, crashed(), owned_task()),
            WhyNot::BeadKind {
                kind: BeadKind::Task,
            },
        ),
        (
            "r8-gate-red",
            scene(Actor::Daemon, verdict(Verdict::Green), owned_task()),
            WhyNot::OtherChange,
        ),
        (
            "r8-conflict",
            scene(Actor::Daemon, landing(LandingResult::Refused), owned_task()),
            WhyNot::OtherChange,
        ),
        (
            "r9",
            scene(Actor::Daemon, landing(LandingResult::Conflict), task()),
            WhyNot::OtherChange,
        ),
        // Held work is expected to stand still.
        (
            "r11",
            scene(Actor::Daemon, ChangeKind::LeaseExpired, owned_task()).held(),
            WhyNot::Hold,
        ),
        // Done without a head: nothing to gate.
        (
            "gate",
            scene(Actor::Daemon, done(None), owned_task()),
            WhyNot::NoHead,
        ),
        // Go was taken back while the gate ran.
        (
            "landing",
            scene(Actor::Daemon, verdict(Verdict::Green), owned_task()).without_go(),
            WhyNot::NoGo,
        ),
        // A conflict is the owner's to mend, not the Slayer's.
        (
            "landing-refused",
            scene(
                Actor::Daemon,
                landing(LandingResult::Conflict),
                owned_task(),
            ),
            WhyNot::OtherChange,
        ),
        // Nobody is assigned: that is for the coordinating role.
        (
            "ready-assigned",
            scene(Actor::Daemon, ChangeKind::BecameReady, task()),
            WhyNot::NotAssigned,
        ),
        // A seat is assigned: it starts by itself.
        (
            "ready-unassigned",
            scene(Actor::Daemon, ChangeKind::BecameReady, assigned_task()),
            WhyNot::Assigned,
        ),
        // Nobody owns it: nobody waited for anything.
        (
            "wait-over",
            scene(Actor::Daemon, ChangeKind::BecameReady, assigned_task()),
            WhyNot::NotOwned,
        ),
        // The coordinating role gave up itself: its report is on the tracker.
        (
            "gave-up",
            scene(
                Actor::Daemon,
                gave_up_of("uac@maykr"),
                bead(BeadKind::Tracker),
            ),
            WhyNot::BeadKind {
                kind: BeadKind::Tracker,
            },
        ),
        // There is a head: the gate runs and the landing follows.
        (
            "nothing-to-land",
            scene(Actor::Daemon, done(Some(HEAD)), owned_task()),
            WhyNot::OtherChange,
        ),
        // Nobody works on it any more.
        (
            "silent",
            scene(Actor::Daemon, ChangeKind::TimerFired, assigned_task()),
            WhyNot::NotOwned,
        ),
        // A hold on the bead of an incident silences it.
        (
            "alarm",
            scene(Actor::Daemon, rang(), bead(BeadKind::Bug)).held(),
            WhyNot::Hold,
        ),
    ]
}

#[test]
fn a_bead_that_became_ready_starts_its_assigned_seat_only_with_go_and_without_an_owner() {
    let ready = || scene(Actor::Daemon, ChangeKind::BecameReady, assigned_task());
    assert_eq!(
        ready().without_go().outcome("ready-assigned"),
        Outcome::NotFired(WhyNot::NoGo)
    );
    // It waits for yet another bead after all.
    assert_eq!(
        ready().not_ready().outcome("ready-assigned"),
        Outcome::NotFired(WhyNot::NotReady)
    );
    assert_eq!(
        ready().held().outcome("ready-assigned"),
        Outcome::NotFired(WhyNot::Hold)
    );
    let mut at_work = ready();
    at_work.bead = owned(assigned_task(), SENTINEL);
    assert_eq!(
        at_work.outcome("ready-assigned"),
        Outcome::NotFired(WhyNot::Owned)
    );
    // Only the daemon finds that a bead became ready.
    let claimed = scene(agent(SENTINEL), ChangeKind::BecameReady, assigned_task());
    assert_eq!(
        claimed.outcome("ready-assigned"),
        Outcome::NotFired(WhyNot::ActorKind {
            actor: ActorKind::Agent
        })
    );
}

#[test]
fn the_alarm_rule_fires_for_the_daemon_and_not_for_an_agent() {
    let rings = |actor| scene(actor, rang(), bead(BeadKind::Bug)).without_go();
    assert_eq!(
        rings(Actor::Daemon).reactions(),
        [woken("uac@maykr", "alarm")]
    );
    for actor in [agent("uac@maykr"), agent(SENTINEL), Actor::Slayer] {
        assert_eq!(rings(actor).reactions(), []);
    }
    // What else the daemon writes about an incident wakes nobody.
    let status = ChangeKind::FieldSet {
        field: "metadata.alarm.status".to_owned(),
        before: Some("triggered".to_owned()),
        after: Some("acknowledged".to_owned()),
    };
    for what in [status, label_added("alarm")] {
        let quiet = scene(Actor::Daemon, what, bead(BeadKind::Bug));
        assert_eq!(quiet.reactions(), []);
    }
}

#[test]
fn an_incident_that_rings_a_sixth_time_is_told_to_the_slayer_once() {
    let ring = |attempts| {
        scene(Actor::Daemon, rang(), bead(BeadKind::Bug))
            .without_go()
            .after("alarm", attempts)
    };
    assert_eq!(ring(4).reactions(), [woken("uac@maykr", "alarm")]);
    assert_eq!(ring(5).outcome("alarm"), Outcome::AfterBound(notice()));
    assert_eq!(ring(6).reactions(), []);
}

#[test]
fn an_owner_whose_wait_is_over_is_woken_only_with_go() {
    let over = || scene(Actor::Daemon, ChangeKind::BecameReady, owned_task());
    // The owner, and not the coordinating role beside it.
    assert_eq!(over().reactions(), [woken(SENTINEL, "wait-over")]);
    assert_eq!(over().without_go().reactions(), []);
    assert_eq!(
        over().without_go().outcome("wait-over"),
        Outcome::NotFired(WhyNot::NoGo)
    );
    assert_eq!(
        over().after("wait-over", 10).reactions(),
        [notice()],
        "ten wakes on one bead are enough"
    );
}

#[test]
fn a_refused_landing_gives_the_slayer_a_notice_and_wakes_nobody() {
    let refused = scene(Actor::Daemon, landing(LandingResult::Refused), owned_task());
    assert_eq!(refused.reactions(), [notice()]);
}

#[test]
fn the_default_set_is_a_valid_rule_file() {
    let set = rule_set(DEFAULT_RULES);
    assert_eq!(set, RuleSet::default_set());
    assert_eq!(set.coordinator(), &parsed("uac"));
    let ids: Vec<&str> = set.rules().iter().map(|rule| rule.id.as_str()).collect();
    assert_eq!(ids, IDS);
}

#[test]
fn every_rule_of_the_default_set_has_a_firing_and_a_silent_case() {
    let ids = BTreeSet::from(IDS);
    let fired: BTreeSet<&str> = firing().iter().map(|(id, ..)| *id).collect();
    let stayed_silent: BTreeSet<&str> = silent().iter().map(|(id, ..)| *id).collect();
    assert_eq!(fired, ids);
    assert_eq!(stayed_silent, ids);
}

#[test]
fn every_rule_of_the_default_set_fires() {
    for (id, scene, reaction) in firing() {
        assert_eq!(scene.outcome(id), Outcome::Fired(reaction.clone()), "{id}");
        assert!(scene.reactions().contains(&reaction), "{id}");
    }
}

#[test]
fn every_rule_of_the_default_set_can_stay_silent() {
    for (id, scene, why) in silent() {
        assert_eq!(scene.outcome(id), Outcome::NotFired(why), "{id}");
    }
}

#[test]
fn go_on_an_idea_wakes_the_planner_and_go_on_work_the_coordinator() {
    let idea = scene(Actor::Slayer, go_applied(), bead(BeadKind::Idea));
    assert_eq!(idea.reactions(), [woken("pm@maykr", "r1")]);
    for kind in [BeadKind::Epic, BeadKind::Task, BeadKind::Bug] {
        let work = scene(Actor::Slayer, go_applied(), bead(kind));
        assert_eq!(work.reactions(), [woken("uac@maykr", "r3")]);
    }
    // A decision and a tracker are neither planned nor built.
    for kind in [BeadKind::Decision, BeadKind::Tracker] {
        assert_eq!(
            scene(Actor::Slayer, go_applied(), bead(kind)).reactions(),
            []
        );
    }
}

#[test]
fn a_comment_by_the_slayer_reaches_the_owner_or_the_addressee_not_both() {
    let plain = scene(Actor::Slayer, comment_to(None), owned_task());
    assert_eq!(plain.reactions(), [woken(SENTINEL, "r2")]);
    let addressed = scene(Actor::Slayer, comment_to(Some("uac@maykr")), owned_task());
    assert_eq!(addressed.reactions(), [woken("uac@maykr", "r4-comment")]);
}

#[test]
fn an_assigned_bead_wakes_its_seat_only_when_work_can_start() {
    let by_uac = || scene(agent("uac@maykr"), assigned(), task());
    assert_eq!(by_uac().reactions(), [woken(SENTINEL, "r4-assign")]);
    assert_eq!(
        by_uac().without_go().outcome("r4-assign"),
        Outcome::NotFired(WhyNot::NoGo)
    );
    assert_eq!(by_uac().held().reactions(), []);
    let taken = scene(agent("uac@maykr"), assigned(), owned_task());
    assert_eq!(taken.outcome("r4-assign"), Outcome::NotFired(WhyNot::Owned));
    // The Slayer may hand out work too.
    let by_slayer = scene(Actor::Slayer, assigned(), task());
    assert_eq!(by_slayer.reactions(), [woken(SENTINEL, "r4-assign")]);
}

#[test]
fn a_crashed_session_is_started_again_twice_then_the_coordinator_hears_of_it() {
    let crash = |attempts| scene(Actor::Daemon, crashed(), owned_task()).after("r7", attempts);
    for attempts in [0, 1] {
        assert_eq!(crash(attempts).reactions(), [woken(SENTINEL, "r7")]);
    }
    let handed_on = Reaction::Summon {
        seat: parsed("uac@maykr"),
        rule: parsed("r7"),
        reason: "Rule r7 reached its bound of 2 attempts on maykr-12.".to_owned(),
    };
    assert_eq!(
        crash(2).outcome("r7"),
        Outcome::AfterBound(handed_on.clone())
    );
    assert_eq!(crash(2).reactions(), [handed_on]);
    assert_eq!(crash(3).reactions(), []);
}

#[test]
fn a_crashed_session_of_a_seat_without_a_bead_is_started_again_twice_then_the_slayer_hears_of_it() {
    let tracker = || bead(BeadKind::Tracker);
    let crash = |seat, attempts| {
        scene(Actor::Daemon, crashed_of(seat), tracker()).after("r7-seat", attempts)
    };
    for seat in ["uac@maykr", "pm@maykr"] {
        for attempts in [0, 1] {
            assert_eq!(crash(seat, attempts).reactions(), [woken(seat, "r7-seat")]);
        }
        assert_eq!(
            crash(seat, 2).outcome("r7-seat"),
            Outcome::AfterBound(notice())
        );
        assert_eq!(crash(seat, 3).reactions(), []);
    }
    // The crash of a seat that owns a bead wakes it once, by R7.
    let owned = scene(Actor::Daemon, crashed(), owned_task());
    assert_eq!(owned.reactions(), [woken(SENTINEL, "r7")]);
    // A report is no crash.
    let reported = scene(Actor::Daemon, waiting(), tracker());
    assert_eq!(reported.reactions(), []);
}

#[test]
fn a_red_gate_goes_back_to_the_owner_three_times_at_most() {
    for (id, what) in [
        ("r8-gate-red", verdict(Verdict::Red)),
        ("r8-conflict", landing(LandingResult::Conflict)),
    ] {
        let red = |attempts| scene(Actor::Daemon, what.clone(), owned_task()).after(id, attempts);
        for attempts in [0, 1, 2] {
            assert_eq!(red(attempts).reactions(), [woken(SENTINEL, id)], "{id}");
        }
        let after = red(3).reactions();
        let [Reaction::Summon { seat, rule, .. }] = after.as_slice() else {
            panic!("{id}: after the third attempt the coordinator is woken, got {after:?}");
        };
        assert_eq!(seat, &parsed("uac@maykr"));
        assert_eq!(rule, &parsed(id));
        assert_eq!(red(4).reactions(), [], "{id}");
    }
}

#[test]
fn an_owner_that_gave_up_wakes_the_coordinating_role() {
    let gave_up = |attempts| {
        let ended = gave_up_of(SENTINEL);
        scene(Actor::Daemon, ended, owned_task()).after("gave-up", attempts)
    };
    for attempts in [0, 1, 2] {
        let woken = [woken("uac@maykr", "gave-up")];
        assert_eq!(gave_up(attempts).reactions(), woken);
    }
    assert_eq!(gave_up(3).reactions(), [notice()]);
    assert_eq!(gave_up(4).reactions(), []);
    // It is news, as a landing is: nobody starts the work again by it.
    let woken = [woken("uac@maykr", "gave-up")];
    assert_eq!(gave_up(0).without_go().reactions(), woken);
    assert_eq!(gave_up(0).held().reactions(), []);
}

#[test]
fn work_with_nothing_to_land_wakes_the_coordinating_role_when_it_is_done() {
    let woken = [woken("uac@maykr", "nothing-to-land")];
    let done_with = |bead| scene(Actor::Daemon, done(None), bead);
    assert_eq!(done_with(owned_task()).reactions(), woken);
    // The bead may be closed, and nobody's, before the daemon reads that its
    // session ended.
    let mut closed = task();
    closed.state = BeadState::Closed;
    assert_eq!(done_with(closed).reactions(), woken);
    // With a head the gate runs, and nothing else happens yet.
    let head = scene(Actor::Daemon, done(Some(HEAD)), owned_task());
    let gate = Reaction::RunGate {
        bead: parsed("maykr-12"),
        head: parsed(HEAD),
    };
    assert_eq!(head.reactions(), [gate]);
}

#[test]
fn a_silent_session_wakes_the_coordinating_role_twice_and_then_the_slayer_hears_of_it() {
    let fell_silent = |attempts| {
        scene(Actor::Daemon, ChangeKind::TimerFired, owned_task()).after("silent", attempts)
    };
    let woken = [woken("uac@maykr", "silent")];
    for attempts in [0, 1] {
        assert_eq!(fell_silent(attempts).reactions(), woken);
    }
    assert_eq!(fell_silent(2).reactions(), [notice()]);
    assert_eq!(fell_silent(3).reactions(), []);
    // It is news: it needs no go.
    assert_eq!(fell_silent(0).without_go().reactions(), woken);
    assert_eq!(fell_silent(0).held().reactions(), []);
}

#[test]
fn a_report_of_the_coordinating_role_itself_wakes_nobody() {
    // A seat that owns no bead has the end of its session on the tracker.
    let done_by_uac = ChangeKind::SessionEnded {
        seat: parsed("uac@maykr"),
        end: SessionEnd::Reported {
            report: Report::Done { head: None },
        },
    };
    for ended in [done_by_uac, gave_up_of("uac@maykr")] {
        let report = scene(Actor::Daemon, ended, bead(BeadKind::Tracker));
        assert_eq!(report.reactions(), []);
    }
}

#[test]
fn a_green_verdict_wakes_the_coordinator_who_asks_for_the_landing() {
    let green = scene(Actor::Daemon, verdict(Verdict::Green), owned_task());
    assert_eq!(green.reactions(), [woken("uac@maykr", "landing")]);
    assert!(
        green
            .reactions()
            .iter()
            .all(|reaction| reaction.name() != ReactionName::Land)
    );
}

#[test]
fn a_project_can_land_on_a_green_verdict_without_asking() {
    let start = DEFAULT_RULES
        .find("[[rule]]\nid = \"landing\"")
        .expect("the landing rule is the last of the file");
    let direct = format!(
        "{}{}",
        &DEFAULT_RULES[..start],
        r#"[[rule]]
id = "landing"
on = { change = "gate_verdict", verdict = "green" }
by = ["system"]
bead = { kinds = ["epic", "task", "bug"] }
require = ["go"]
reaction = "land"
"#
    );
    let set = rule_set(&direct);
    assert_eq!(set.rules().len(), IDS.len());
    let green = change(Actor::Daemon, verdict(Verdict::Green));
    let land = Reaction::Land {
        bead: parsed("maykr-12"),
        head: parsed(HEAD),
    };
    assert_eq!(set.match_change(&green, &owned_task(), &context()), [land]);

    let mut no_go = context();
    no_go.go = false;
    assert_eq!(set.match_change(&green, &owned_task(), &no_go), []);
    let mut held = context();
    held.hold = true;
    assert_eq!(set.match_change(&green, &owned_task(), &held), []);
    let red = change(Actor::Daemon, verdict(Verdict::Red));
    assert!(
        set.match_change(&red, &owned_task(), &context())
            .iter()
            .all(|reaction| reaction.name() != ReactionName::Land)
    );
}

#[test]
fn a_hold_applied_stops_the_session_under_the_default_set() {
    let hold = scene(Actor::Slayer, label_added("steer:hold"), owned_task()).held();
    assert_eq!(
        hold.reactions(),
        [Reaction::StopSession {
            bead: parsed("maykr-12")
        }]
    );
}

#[test]
fn the_default_set_leaves_a_held_bead_alone() {
    let set = RuleSet::default_set();
    let mut held = context();
    held.hold = true;
    let mut beads = vec![decision()];
    for kind in BeadKind::ALL {
        beads.push(bead(*kind));
        beads.push(owned(bead(*kind), SENTINEL));
    }
    for what in every_kind_of_change() {
        for actor in [Actor::Slayer, Actor::Daemon, agent("uac@maykr")] {
            for bead in &beads {
                for attempts in 0..5 {
                    let mut context = held.clone();
                    for id in IDS {
                        context.attempts.insert(parsed(id), attempts);
                    }
                    let change = change(actor.clone(), what.clone());
                    // A landing the forge refused is told to the Slayer
                    // all the same: a notice makes nothing go on.
                    let refused = matches!(
                        what,
                        ChangeKind::LandingResult {
                            result: LandingResult::Refused
                        }
                    );
                    for reaction in set.match_change(&change, bead, &context) {
                        let wanted = if refused && actor == Actor::Daemon {
                            ReactionName::NotifySlayer
                        } else {
                            ReactionName::StopSession
                        };
                        assert_eq!(reaction.name(), wanted, "{change:?} on {bead:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_bug_filed_by_the_slayer_can_wake_a_triage_role() {
    // R10 of the scenario walk. It is not in the default set: the first cut
    // has no triage role. A Project that has one writes this rule.
    let set = rule_set(
        r#"
        coordinator = "uac"

        [[rule]]
        id = "r10"
        on = { change = "created" }
        by = ["human"]
        bead = { kinds = ["bug"] }
        reaction = "summon"
        target = { to = "role", role = "triage", scope = "project" }
        reason = "The Slayer filed this bug. Reproduce it and say what it needs."
        bound = { max = 1, then = "notify_slayer" }
        "#,
    );
    let created = |actor, kind| change(actor, ChangeKind::Created { kind });
    let mut no_go = context();
    no_go.go = false;
    let woken = set.match_change(
        &created(Actor::Slayer, BeadKind::Bug),
        &bead(BeadKind::Bug),
        &no_go,
    );
    assert!(
        matches!(woken.as_slice(), [Reaction::Summon { seat, .. }] if seat == &parsed("triage@maykr"))
    );
    // A bug an agent files wakes nobody.
    let by_agent = created(agent(SENTINEL), BeadKind::Bug);
    assert_eq!(
        set.match_change(&by_agent, &bead(BeadKind::Bug), &no_go),
        []
    );
    let task = created(Actor::Slayer, BeadKind::Task);
    assert_eq!(set.match_change(&task, &bead(BeadKind::Task), &no_go), []);
}
