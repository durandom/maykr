//! The data layer: asks the daemon through its API, and nobody else.

use maykr_api::{
    Envelope, ErrorCode, OnboardAsk, OnboardOpenedView, OpeningView, Reply, Request, Response,
    SeatOpenedView, SwitchedView, Transport, TransportError, Verb, WhichSession,
};
use maykr_core::{ChangeSeq, ProjectKey, RoleName};

use crate::ask::{Ask, Detail, Sessions, Snapshot, Source, Told, Trouble, Write};

/// The daemon behind a transport.
///
/// The token is asked for with every call: a login made in another window
/// is found without starting the browser again, and so is a logout.
pub struct Daemon<T, K> {
    transport: T,
    token: K,
    /// What the mux calls the terminal the browser runs in.
    terminal: Option<String>,
}

impl<T, K> Daemon<T, K>
where
    T: Transport,
    K: FnMut() -> Result<Option<String>, String>,
{
    pub fn new(transport: T, token: K) -> Self {
        Self {
            transport,
            token,
            terminal: None,
        }
    }

    /// The same way to the daemon, for a browser that runs in a terminal of
    /// the mux: the daemon is told its name with an opening and with a jump,
    /// so that the app of that terminal can be asked to show the session.
    #[must_use]
    pub fn asked_from(mut self, terminal: Option<String>) -> Self {
        self.terminal = terminal;
        self
    }

    fn call(&mut self, project: Option<&ProjectKey>, verb: Verb) -> Result<Reply, Trouble> {
        let envelope = Envelope {
            token: (self.token)().map_err(Trouble::NotLoggedIn)?,
            request: Request {
                project: project.cloned(),
                verb,
            },
        };
        match self.transport.call(&envelope) {
            Ok(Response::Done(reply)) => Ok(reply),
            Ok(Response::Refused(error)) => Err(match error.code {
                ErrorCode::NoToken
                | ErrorCode::UnknownToken
                | ErrorCode::DeadToken
                | ErrorCode::NotSlayer => Trouble::NotLoggedIn(error.message),
                code => Trouble::Refused {
                    code,
                    message: error.message,
                },
            }),
            Err(error) => {
                let why = error.to_string();
                Err(match error {
                    TransportError::Unreachable { .. } => Trouble::Unreachable(why),
                    TransportError::NoAnswer { .. } => Trouble::Silent(why),
                    TransportError::Garbled { .. } => Trouble::Garbled(why),
                })
            }
        }
    }

    /// The last change of a Project, and the latest one after `seen`.
    fn since(
        &mut self,
        project: &ProjectKey,
        seen: ChangeSeq,
        limit: Option<u32>,
    ) -> Result<(ChangeSeq, Option<Box<maykr_core::Change>>), Trouble> {
        let verb = Verb::Changes {
            since: seen,
            bead: None,
            limit,
        };
        match self.call(Some(project), verb)? {
            Reply::Changes { last, changes, .. } => {
                Ok((last, changes.into_iter().next_back().map(Box::new)))
            }
            other => Err(odd(&other)),
        }
    }

    fn inbox(&mut self, project: &ProjectKey) -> Result<Vec<maykr_api::InboxView>, Trouble> {
        match self.call(Some(project), Verb::Inbox {})? {
            Reply::Inbox { items } => Ok(items),
            // A seat's own inbox: whoever calls is a session.
            Reply::Mail { .. } => Err(Trouble::NotLoggedIn(
                "the token in the login file is a session's".to_owned(),
            )),
            other => Err(odd(&other)),
        }
    }

    fn openings(&mut self, project: &ProjectKey) -> Result<Vec<OpeningView>, Trouble> {
        match self.call(Some(project), Verb::Openings {})? {
            Reply::Openings { openings } => Ok(openings),
            other => Err(odd(&other)),
        }
    }

    /// Has a session opened. What the Slayer saw on the screen is asked
    /// for, also where it is what the role file says: that may have
    /// changed since.
    fn open(
        &mut self,
        project: &ProjectKey,
        role: &RoleName,
        harness: String,
        (yolo, interactive): (bool, bool),
    ) -> Result<Box<SeatOpenedView>, Trouble> {
        let verb = Verb::SeatOpen {
            role: role.clone(),
            harness: Some(harness),
            yolo: Some(yolo),
            interactive: Some(interactive),
            asked_from: self.terminal.clone(),
        };
        match self.call(Some(project), verb)? {
            Reply::SeatOpened(opened) => Ok(opened),
            other => Err(odd(&other)),
        }
    }

    fn sessions(&mut self) -> Result<Box<Sessions>, Trouble> {
        match self.call(None, Verb::Sessions {})? {
            Reply::Sessions {
                arenas,
                sessions,
                problems,
            } => Ok(Box::new(Sessions {
                arenas,
                sessions,
                problems,
            })),
            other => Err(odd(&other)),
        }
    }

    fn switch(&mut self, session: WhichSession) -> Result<Box<SwitchedView>, Trouble> {
        let verb = Verb::SessionSwitch {
            session,
            asked_from: self.terminal.clone(),
        };
        match self.call(None, verb)? {
            Reply::SessionSwitched(switched) => Ok(switched),
            other => Err(odd(&other)),
        }
    }

    /// Has an onboarding session opened, as it stood in the box.
    fn onboard(&mut self, mut ask: OnboardAsk) -> Result<Box<OnboardOpenedView>, Trouble> {
        ask.asked_from.clone_from(&self.terminal);
        match self.call(None, Verb::OnboardOpen { ask })? {
            Reply::OnboardOpened(opened) => Ok(opened),
            other => Err(odd(&other)),
        }
    }

    fn snapshot(&mut self, project: &ProjectKey) -> Result<Box<Snapshot>, Trouble> {
        // The number first: a change made while the rest is read has a
        // greater one, and the next look finds it.
        let (seen, _) = self.since(project, ChangeSeq(0), Some(0))?;
        let briefing = match self.call(Some(project), Verb::Briefing {})? {
            Reply::Briefing(card) => *card,
            other => return Err(odd(&other)),
        };
        let all = Verb::List {
            kind: None,
            state: None,
            label: None,
            parent: None,
            assigned: None,
            steering: true,
            limit: None,
        };
        let beads = match self.call(Some(project), all)? {
            Reply::Beads { beads, .. } => beads,
            other => return Err(odd(&other)),
        };
        let inbox = self.inbox(project)?;
        Ok(Box::new(Snapshot {
            seen,
            briefing,
            beads,
            inbox,
        }))
    }

    fn detail(
        &mut self,
        project: &ProjectKey,
        bead: &maykr_core::BeadId,
        log: bool,
    ) -> Result<Box<Detail>, Trouble> {
        let shown = match self.call(Some(project), Verb::Show { bead: bead.clone() })? {
            Reply::Bead(shown) => *shown,
            other => return Err(odd(&other)),
        };
        let log = if log {
            let history = Verb::Changes {
                since: ChangeSeq(0),
                bead: Some(bead.clone()),
                limit: None,
            };
            match self.call(Some(project), history)? {
                Reply::Changes { changes, .. } => Some(changes),
                other => return Err(odd(&other)),
            }
        } else {
            None
        };
        Ok(Box::new(Detail { bead: shown, log }))
    }

    fn write(&mut self, project: &ProjectKey, write: Write) -> Result<(), Trouble> {
        let verb = match write {
            Write::Apply(token) => Verb::Apply { token },
            Write::Comment { bead, text } => Verb::Comment { bead, text },
            Write::LabelAdd { bead, label } => Verb::LabelAdd { bead, label },
            Write::LabelRemove { bead, label } => Verb::LabelRemove { bead, label },
            Write::Answer {
                decision,
                option,
                text,
            } => Verb::Answer {
                decision,
                option,
                text,
            },
            Write::Dismiss(bead) => Verb::Dismiss { bead },
        };
        self.call(Some(project), verb).map(|_| ())
    }
}

/// An answer to another question than the one asked.
fn odd(reply: &Reply) -> Trouble {
    let kind = serde_json::to_value(reply).ok();
    let kind = kind.and_then(|value| Some(value.get("type")?.as_str()?.to_owned()));
    Trouble::Garbled(format!(
        "the daemon answered something else ({}): it is not of this version",
        kind.as_deref().unwrap_or("unknown")
    ))
}

impl<T, K> Source for Daemon<T, K>
where
    T: Transport,
    K: FnMut() -> Result<Option<String>, String>,
{
    fn answer(&mut self, ask: Ask) -> Told {
        match ask {
            Ask::Projects => Told::Projects(match self.call(None, Verb::ProjectList {}) {
                Ok(Reply::Projects { projects }) => Ok(projects),
                Ok(other) => Err(odd(&other)),
                Err(trouble) => Err(trouble),
            }),
            Ask::Project(project) => {
                let snapshot = self.snapshot(&project);
                Told::Project(project, snapshot)
            }
            Ask::Waiting(project) => {
                let waiting = self
                    .since(&project, ChangeSeq(0), Some(0))
                    .and_then(|(last, _)| Ok((last, self.inbox(&project)?)));
                Told::Waiting(project, waiting)
            }
            Ask::Since { project, seen } => {
                let news = self.since(&project, seen, None);
                Told::Since(project, news)
            }
            Ask::Bead { project, bead, log } => {
                let detail = self.detail(&project, &bead, log);
                Told::Bead(project, bead, detail)
            }
            Ask::Preview {
                project,
                action,
                bead,
            } => {
                let verb = Verb::Preview {
                    action,
                    bead: bead.clone(),
                };
                let preview = match self.call(Some(&project), verb) {
                    Ok(Reply::Preview(preview)) => Ok(preview),
                    Ok(other) => Err(odd(&other)),
                    Err(trouble) => Err(trouble),
                };
                Told::Preview {
                    project,
                    action,
                    bead,
                    preview,
                }
            }
            Ask::Write { project, write } => Told::Written(self.write(&project, write)),
            Ask::Openings(project) => {
                let openings = self.openings(&project);
                Told::Openings(project, openings)
            }
            Ask::Open {
                project,
                role,
                harness,
                yolo,
                interactive,
            } => {
                let opened = self.open(&project, &role, harness, (yolo, interactive));
                Told::Opened {
                    project,
                    role,
                    opened,
                }
            }
            Ask::Sessions => Told::Sessions(self.sessions()),
            Ask::Switch(session) => {
                let switched = self.switch(session.clone());
                Told::Switched(session, switched)
            }
            Ask::Look { path, arena, key } => {
                let look = Verb::OnboardLook {
                    path: path.clone(),
                    arena: arena.clone(),
                    key: key.clone(),
                };
                let looked = match self.call(None, look) {
                    Ok(Reply::OnboardLook(looked)) => Ok(looked),
                    Ok(other) => Err(odd(&other)),
                    Err(trouble) => Err(trouble),
                };
                Told::Looked {
                    path,
                    arena,
                    key,
                    looked,
                }
            }
            Ask::Onboard(ask) => Told::Onboarded(self.onboard(*ask)),
            Ask::EndOnboarding(key) => {
                let close = Verb::OnboardClose { key: key.clone() };
                let ended = match self.call(None, close) {
                    Ok(Reply::OnboardClosed {
                        was_open, hidden, ..
                    }) => Ok((was_open, hidden)),
                    Ok(other) => Err(odd(&other)),
                    Err(trouble) => Err(trouble),
                };
                Told::OnboardingEnded(key, ended)
            }
        }
    }
}
