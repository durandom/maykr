//! An Arena on another host that does not answer: what it costs, what is
//! done with it, and what the Slayer hears. Time is a number here, moved
//! by whatever hangs: no test waits.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use maykr_api::{ASK, AWAY, ONE_CALL};
use maykr_core::{
    ArenaExec, ArenaName, Call, ExecError, Mux, MuxError, Ran, SessionState, SummonId, Switched,
};
use maykr_daemon::{Contacts, Watched};
use maykr_engine::{ManagedTool, MuxSessions, Tools, Upgrade};
use maykr_testkit::{FakeMux, FakeTool, StepLog};

const fn s(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// How a host answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Host {
    There,
    /// Nothing comes back: a question costs `ASK`, a command `ONE_CALL`.
    Hangs,
    /// It answers a question, and every command breaks off.
    Breaks,
    /// It answers a question, and refuses the next connection.
    Refuses,
}

/// A host, and the time that goes by while it is asked.
struct Far {
    clock: Rc<Cell<Duration>>,
    host: Cell<Host>,
    calls: RefCell<Vec<String>>,
    /// What a tidying finds.
    left: Cell<u32>,
}

impl ArenaExec for Far {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let asks = call.args.last().is_some_and(|arg| arg == ":");
        let tidies = call.args.iter().any(|arg| arg.contains("token.before"));
        let what = match (asks, tidies) {
            (true, _) => "ask",
            (_, true) => "tidy",
            _ => call.program.as_str(),
        };
        self.calls.borrow_mut().push(what.to_owned());
        // A question is held to its short limit, whatever the job has left.
        let left = maykr_bounded::Job::left();
        assert!(!asks || left.is_some_and(|left| left <= ASK), "{left:?}");
        let costs = if asks { ASK } else { ONE_CALL };
        let host = self.host.get();
        if host == Host::Hangs || (host == Host::Breaks && !asks) {
            self.clock.set(self.clock.get() + costs);
            return Err(ExecError::BrokeOff {
                arena: arena.clone(),
                reason: format!("no answer within {costs:?}"),
            });
        }
        if host == Host::Refuses && !asks {
            return Err(ExecError::Unreachable {
                arena: arena.clone(),
                reason: "connection refused".to_owned(),
            });
        }
        let gone = if tidies { self.left.take() } else { 0 };
        Ok(Ran {
            code: Some(0),
            stdout: "gone\n".repeat(gone as usize),
            stderr: String::new(),
        })
    }
}

fn triton() -> ArenaName {
    "triton".parse().unwrap()
}

struct Bench {
    clock: Rc<Cell<Duration>>,
    far: Rc<Far>,
    contacts: Contacts,
    exec: Rc<dyn ArenaExec>,
}

impl Bench {
    fn new() -> Self {
        let clock = Rc::new(Cell::new(Duration::ZERO));
        let far = Rc::new(Far {
            clock: Rc::clone(&clock),
            host: Cell::new(Host::There),
            calls: RefCell::default(),
            left: Cell::new(0),
        });
        let read = Rc::clone(&clock);
        let contacts = Contacts::by_clock(Rc::new(move || read.get()));
        let way: Rc<dyn ArenaExec> = Rc::clone(&far) as _;
        let exec = contacts.watch(&triton(), way, Some(PathBuf::from("/work")));
        Self {
            clock,
            far,
            contacts,
            exec,
        }
    }

    fn pass(&self, time: Duration) {
        self.clock.set(self.clock.get() + time);
    }

    fn run(&self) -> Result<Ran, ExecError> {
        self.exec.run(&triton(), &Call::new("/bin/ls", &["/"]))
    }

    fn calls(&self) -> Vec<String> {
        self.far.calls.take()
    }

    /// Everything it does by itself now.
    fn settle(&self) -> Vec<String> {
        std::iter::from_fn(|| self.contacts.turn())
            .take(20)
            .collect()
    }
}

#[test]
fn an_arena_not_heard_from_lately_is_asked_before_a_command_and_then_left_to_work() {
    let b = Bench::new();
    b.run().unwrap();
    b.run().unwrap();
    assert_eq!(b.calls(), ["ask", "/bin/ls", "/bin/ls"]);
    b.pass(s(9));
    b.run().unwrap();
    assert_eq!(b.calls(), ["/bin/ls"]);
    b.pass(s(11));
    b.run().unwrap();
    assert_eq!(b.calls(), ["ask", "/bin/ls"]);
}

#[test]
fn an_arena_that_hangs_costs_one_short_question_and_not_one_timeout_per_command() {
    let b = Bench::new();
    b.far.host.set(Host::Hangs);
    let began = b.clock.get();
    for _ in 0..30 {
        assert!(b.run().is_err());
    }
    assert_eq!(b.calls(), ["ask"]);
    assert_eq!(b.clock.get() - began, ASK);
    // And so for as long as it is left alone, then once more.
    b.pass(AWAY - s(1));
    assert!(b.run().is_err());
    assert_eq!(b.calls(), Vec::<String>::new());
    b.pass(s(1));
    assert!(b.run().is_err() && b.run().is_err());
    assert_eq!(b.calls(), ["ask"]);
}

#[test]
fn an_arena_that_goes_away_in_the_middle_costs_one_command_and_one_question() {
    let b = Bench::new();
    b.run().unwrap();
    b.calls();
    b.far.host.set(Host::Hangs);
    let began = b.clock.get();
    for _ in 0..30 {
        assert!(b.run().is_err());
    }
    assert_eq!(b.calls(), ["/bin/ls", "ask"]);
    assert_eq!(b.clock.get() - began, ONE_CALL + ASK);
}

#[test]
fn a_command_that_breaks_off_on_an_arena_that_is_there_does_not_make_it_away() {
    let b = Bench::new();
    b.far.host.set(Host::Breaks);
    assert!(b.run().is_err());
    b.far.host.set(Host::There);
    b.run().unwrap();
    assert_eq!(b.calls(), ["ask", "/bin/ls", "ask", "/bin/ls"]);
}

/// Whoever started a session there gives the start back only when nothing
/// was done: what the way says of a command comes through as it is, and a
/// command nobody sent never began.
#[test]
fn whether_a_command_began_is_told_as_the_way_tells_it() {
    let never = |ran: Result<Ran, ExecError>| {
        let refused = ran.unwrap_err();
        assert!(
            matches!(refused, ExecError::Unreachable { .. }),
            "{refused:?}"
        );
    };
    let b = Bench::new();
    b.far.host.set(Host::Breaks);
    let broke_off = b.run().unwrap_err();
    assert!(
        matches!(broke_off, ExecError::BrokeOff { .. }),
        "{broke_off:?}"
    );
    b.far.host.set(Host::Refuses);
    never(b.run());
    // The question before it did nothing there, and the command was not
    // sent: that the question broke off is no word about the command.
    b.far.host.set(Host::Hangs);
    never(b.run());
    b.calls();
    never(b.run());
    assert_eq!(b.calls(), Vec::<String>::new());
}

#[test]
fn nothing_is_begun_there_when_the_job_has_no_time_left_for_it() {
    let b = Bench::new();
    b.run().unwrap();
    b.calls();
    {
        let _job = maykr_bounded::Job::begin(s(1));
        let refused = b.run().unwrap_err();
        assert!(
            matches!(refused, ExecError::Unreachable { .. }),
            "{refused:?}"
        );
        b.pass(s(60));
        assert!(b.run().is_err(), "nor asked");
    }
    assert_eq!(b.calls(), Vec::<String>::new());
    // That says nothing about the Arena.
    b.run().unwrap();
}

#[test]
fn it_is_asked_on_its_rhythm_told_once_and_heard_when_it_is_back() {
    let b = Bench::new();
    // Tidied twice: that it is asked later is not for that.
    b.settle();
    b.pass(AWAY);
    b.settle();
    b.calls();
    b.far.host.set(Host::Hangs);
    b.pass(s(20));
    assert!(b.run().is_err());
    // A short absence is nobody's concern.
    let said = b.contacts.turn().unwrap();
    assert!(said.contains("triton: it does not answer"), "{said}");
    assert_eq!(b.contacts.untold(), []);
    assert_eq!(b.settle(), Vec::<String>::new());
    b.calls();
    // Still away after the rest: it is asked, and the Slayer is to hear.
    let mut told = 0;
    for round in 0..5 {
        b.pass(AWAY);
        assert_eq!(b.settle(), Vec::<String>::new(), "round {round}");
        assert_eq!(b.calls(), ["ask"], "round {round}");
        for (arena, text) in b.contacts.untold() {
            assert!(text.contains("The arena triton does not answer"), "{text}");
            b.contacts.told(&arena);
            told += 1;
        }
    }
    assert_eq!(told, 1);
    // Back: nobody has to ask for it, and it is tidied.
    b.far.host.set(Host::There);
    b.far.left.set(2);
    b.pass(AWAY);
    let said = b.settle().join("; ");
    assert!(said.contains("it answers again"), "{said}");
    assert!(said.contains("2 tokens"), "{said}");
    assert_eq!(b.calls(), ["ask", "tidy"]);
    b.run().unwrap();
    // The next absence is another one.
    b.far.host.set(Host::Hangs);
    for _ in 0..3 {
        b.pass(AWAY);
        b.settle();
    }
    assert_eq!(b.contacts.untold().len(), 1);
}

#[test]
fn an_arena_is_tidied_at_the_first_contact_and_once_more_when_what_was_cut_off_is_over() {
    let b = Bench::new();
    b.far.left.set(1);
    let said = b.settle().join("; ");
    assert!(said.contains("1 tokens that a start had left"), "{said}");
    assert_eq!(b.calls(), ["ask", "tidy"]);
    b.pass(AWAY);
    b.settle();
    assert_eq!(b.calls(), ["ask", "tidy"]);
    for _ in 0..5 {
        b.pass(AWAY);
        b.settle();
    }
    assert_eq!(b.calls(), Vec::<String>::new(), "and then no more");
    // A command that broke off may have left something too.
    b.far.host.set(Host::Breaks);
    assert!(b.run().is_err());
    b.far.host.set(Host::There);
    b.settle();
    assert_eq!(b.calls(), ["ask", "/bin/ls", "ask", "tidy"]);
    // And once more when nothing of it can run on there.
    b.pass(AWAY);
    b.settle();
    assert_eq!(b.calls(), ["ask", "tidy"]);
}

/// A mux that takes its time before it answers or fails, as the real one
/// does when its server does not answer.
struct Slow {
    inner: FakeMux,
    clock: Rc<Cell<Duration>>,
    takes: Rc<Cell<Duration>>,
    asked: Rc<Cell<u32>>,
}

impl Mux for Slow {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &maykr_core::SummonId,
        spec: &maykr_core::LaunchSpec,
    ) -> Result<maykr_core::Started, MuxError> {
        self.inner.start(arena, id, spec)
    }
    fn list(&self, arena: &ArenaName) -> Result<Vec<maykr_core::Session>, MuxError> {
        self.asked.set(self.asked.get() + 1);
        self.clock.set(self.clock.get() + self.takes.get());
        self.inner.list(arena)
    }
    fn state(&self, arena: &ArenaName, id: &maykr_core::SummonId) -> SessionState {
        self.inner.state(arena, id)
    }
    fn send(
        &mut self,
        arena: &ArenaName,
        id: &maykr_core::SummonId,
        text: &str,
    ) -> Result<(), MuxError> {
        self.inner.send(arena, id, text)
    }
    fn stop(&mut self, arena: &ArenaName, id: &maykr_core::SummonId) -> Result<(), MuxError> {
        self.inner.stop(arena, id)
    }
    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        self.asked.set(self.asked.get() + 1);
        self.clock.set(self.clock.get() + self.takes.get());
        self.inner.switch_to(arena, id, from)
    }
}

#[test]
fn the_mux_of_an_arena_that_is_away_is_not_asked() {
    let b = Bench::new();
    let fake = FakeMux::new();
    let mux = Watched::new(fake, b.contacts.clone());
    assert_eq!(mux.list(&triton()), Ok(Vec::new()));
    b.far.host.set(Host::Hangs);
    b.pass(s(20));
    let refused = mux.list(&triton()).unwrap_err();
    assert!(
        matches!(refused, MuxError::Unreachable { .. }),
        "{refused:?}"
    );
    let id = "1:r4:uac@maykr".parse().unwrap();
    assert!(matches!(
        mux.state(&triton(), &id),
        SessionState::Unknown { .. }
    ));
    b.calls();
    for _ in 0..10 {
        assert!(mux.list(&triton()).is_err());
    }
    assert_eq!(b.calls(), Vec::<String>::new());
    // Another Arena, one nobody watches, is asked as ever.
    assert_eq!(mux.list(&"ganymede".parse().unwrap()), Ok(Vec::new()));
}

#[test]
fn an_arena_that_is_away_may_have_a_session_so_no_tool_is_changed() {
    let b = Bench::new();
    let mux = Watched::new(FakeMux::new(), b.contacts.clone());
    let steps = StepLog::new();
    let tool = FakeTool::new().logging(&steps);
    tool.offer(&"1.1".parse().unwrap());
    let ganymede: ArenaName = "ganymede".parse().unwrap();
    // A tool of this host, which every session runs on: triton counts too.
    let mut tools = Tools::new().with(ManagedTool {
        name: "maykr".parse().unwrap(),
        arena: ganymede.clone(),
        tool: Box::new(tool.clone()),
        backup: None,
    });
    let mut upgrade = || {
        let everywhere = MuxSessions::new(&mux, [ganymede.clone(), triton()]);
        let name = "maykr".parse().unwrap();
        let mut done = tools.upgrade(&name, None, &everywhere).unwrap();
        done.remove(0).outcome
    };
    b.far.host.set(Host::Hangs);

    for _ in 0..3 {
        let outcome = upgrade();
        assert!(
            matches!(&outcome, Upgrade::SessionsUnknown { reason } if reason.contains("triton")),
            "{outcome:?}"
        );
    }

    assert_eq!(steps.steps(), Vec::<String>::new());
    // Nobody waited more than once to be told so.
    assert_eq!(b.calls(), ["ask"]);
    b.far.host.set(Host::There);
    b.pass(AWAY);
    assert!(upgrade().good());
}

#[test]
fn a_mux_that_hangs_on_a_host_that_is_there_costs_one_call_in_a_rest() {
    let b = Bench::new();
    let fake = FakeMux::new();
    let (takes, asked) = (Rc::new(Cell::new(s(0))), Rc::new(Cell::new(0)));
    let slow = Slow {
        inner: fake.clone(),
        clock: Rc::clone(&b.clock),
        takes: Rc::clone(&takes),
        asked: Rc::clone(&asked),
    };
    let mux = Watched::new(slow, b.contacts.clone());
    // One that refuses at once is asked every time: it costs nothing.
    fake.make_unreachable(&triton());
    for _ in 0..3 {
        assert!(mux.list(&triton()).is_err());
    }
    assert_eq!(asked.replace(0), 3);
    takes.set(s(9));
    let began = b.clock.get();
    for _ in 0..10 {
        assert!(mux.list(&triton()).is_err());
    }
    assert_eq!((asked.replace(0), b.clock.get() - began), (1, s(9)));
    // That the host answers a command does not make its mux answer.
    b.pass(AWAY);
    b.run().unwrap();
    assert!(mux.list(&triton()).is_err() && mux.list(&triton()).is_err());
    assert_eq!(asked.replace(0), 1);
    assert_eq!(b.contacts.untold().len(), 1);
    fake.make_reachable(&triton());
    b.pass(AWAY);
    assert!(mux.list(&triton()).is_ok());
    let said = b.settle().join("; ");
    assert!(said.contains("it answers again"), "{said}");
}

/// That no app shows a session says nothing against its Arena: the mux was
/// there to say so, however long it took. One that failed after as long did
/// not answer, and is left alone for a while like any other.
#[test]
fn a_switch_nobody_answered_does_not_make_the_arena_away() {
    let b = Bench::new();
    let fake = FakeMux::new();
    let (takes, asked) = (Rc::new(Cell::new(s(9))), Rc::new(Cell::new(0)));
    let slow = Slow {
        inner: fake.clone(),
        clock: Rc::clone(&b.clock),
        takes: Rc::clone(&takes),
        asked: Rc::clone(&asked),
    };
    let mut mux = Watched::new(slow, b.contacts.clone());
    let id: SummonId = "1:r4:uac@maykr".parse().unwrap();

    for _ in 0..3 {
        let answer = mux.switch_to(&triton(), &id, None);
        assert!(matches!(answer, Ok(Switched::No { .. })), "{answer:?}");
    }
    assert_eq!(mux.list(&triton()), Ok(Vec::new()));
    assert_eq!(asked.replace(0), 4, "it is asked every time");

    fake.make_unreachable(&triton());
    for _ in 0..3 {
        assert!(mux.switch_to(&triton(), &id, None).is_err());
    }
    assert!(mux.list(&triton()).is_err());
    assert_eq!(asked.replace(0), 1, "one that is away is not asked");
}
