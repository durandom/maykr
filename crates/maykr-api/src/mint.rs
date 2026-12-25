//! A mux that mints: every session the engine starts gets its token.

use maykr_core::{
    ArenaName, LaunchSpec, Mux, MuxError, Secret, Session, SessionState, Started, SummonId,
};
use maykr_core::{Following, ProgramStatus, Screen, Seen, Sent, SessionView, Switched};

use crate::Tokens;

/// A mux in front of another that mints a session token whenever a session
/// is started, before the start is made, so the token is there when the
/// session makes its first call, and hands it to the mux in the launch
/// spec: the session finds it in its environment. Everything else goes
/// straight through.
///
/// A seat has one session, so a new session of a seat makes every older
/// token of that seat dead. A start that started nothing leaves no token
/// behind.
///
/// Who mints, kills. A start that comes with a token in its spec was
/// minted for by whoever asked for it: no second token is minted here, and
/// none is killed or ended. The session is handed the one it came with.
#[derive(Debug)]
pub struct Minting<'a, M, T> {
    inner: M,
    tokens: &'a mut T,
}

impl<'a, M, T> Minting<'a, M, T> {
    pub fn new(inner: M, tokens: &'a mut T) -> Self {
        Self { inner, tokens }
    }
}

impl<M: Mux, T: Tokens> Mux for Minting<'_, M, T> {
    fn start(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        spec: &LaunchSpec,
    ) -> Result<Started, MuxError> {
        if spec.run.token.is_some() {
            return self.inner.start(arena, id, spec);
        }
        // Without a token the session could call nobody: no start.
        let minted = match self.tokens.mint_session(&spec.seat, id) {
            Ok(minted) => minted,
            Err(error) => {
                return Err(MuxError::Unreachable {
                    arena: arena.clone(),
                    reason: format!("no session token could be minted: {error}"),
                });
            }
        };
        let mut spec = spec.clone();
        spec.run.token = Some(Secret::new(minted.token.clone()));
        let started = self.inner.start(arena, id, &spec);
        if let Ok(Started::New) = started {
            // Should an old token not die here, the next beat finds that
            // its session is gone.
            if let Ok(live) = self.tokens.sessions() {
                for grant in live {
                    if grant.seat == spec.seat && grant.session != minted.session {
                        let _ = self.tokens.end_session(&grant.session);
                    }
                }
            }
        } else {
            let _ = self.tokens.kill(&minted.token);
        }
        started
    }

    fn list(&self, arena: &ArenaName) -> Result<Vec<Session>, MuxError> {
        self.inner.list(arena)
    }

    fn state(&self, arena: &ArenaName, id: &SummonId) -> SessionState {
        self.inner.state(arena, id)
    }

    fn send(&mut self, arena: &ArenaName, id: &SummonId, text: &str) -> Result<(), MuxError> {
        self.inner.send(arena, id, text)
    }

    fn stop(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.inner.stop(arena, id)
    }

    fn view(&self, arena: &ArenaName, id: &SummonId) -> SessionView {
        self.inner.view(arena, id)
    }

    fn screen(&self, arena: &ArenaName, id: &SummonId) -> Result<Screen, MuxError> {
        self.inner.screen(arena, id)
    }

    fn send_if_unchanged(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        text: &str,
        seen: &Seen,
    ) -> Result<Sent, MuxError> {
        self.inner.send_if_unchanged(arena, id, text, seen)
    }

    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError> {
        self.inner.switch_to(arena, id, from)
    }

    fn forget(&mut self, arena: &ArenaName, id: &SummonId) -> Result<(), MuxError> {
        self.inner.forget(arena, id)
    }

    fn follow(&self, arena: &ArenaName) -> Result<Box<dyn Following>, MuxError> {
        self.inner.follow(arena)
    }

    fn report_command(&self, status: ProgramStatus) -> Option<String> {
        self.inner.report_command(status)
    }
}
