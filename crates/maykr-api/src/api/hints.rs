//! The hints of a Session: what the daemon adds to its answers.

use maykr_core::{BeadStore, Timestamp};
use maykr_engine::NoWork;

use super::{Api, Caller, open, seated};
use crate::answer::{Answer, Hint, MAX_HINTS};
use crate::{
    ApiError, Credentials, ErrorCode, Projects, Request, Response, SlayerProof, Tokens, Verb,
};

/// The part of a lease that is "soon": a hint comes when no more than one
/// part in this many is left.
const LEASE_PARTS: u128 = 4;

impl<P: Projects, T: Tokens, V: SlayerProof> Api<P, T, V> {
    /// Answers one request as `handle` does, and adds the hints for the
    /// Session that asked: at most two, the most pressing first. They are
    /// found after the request was carried out, so they say what holds
    /// now. The Slayer gets none, nobody gets none, and a Session that
    /// ended with this request gets none.
    pub fn answer(
        &mut self,
        request: &Request,
        credentials: &Credentials,
        now: Timestamp,
    ) -> Answer {
        let response = self.handle(request, credentials, now);
        let hints = self.hints(request, credentials, &response, now);
        Answer {
            response,
            hints: hints.unwrap_or_default(),
        }
    }

    /// What matters now to the Session that asked. Whatever cannot be
    /// found out is left out: a hint never stands in the way of an answer.
    fn hints(
        &mut self,
        request: &Request,
        credentials: &Credentials,
        response: &Response,
        now: Timestamp,
    ) -> Option<Vec<Hint>> {
        let verb = &request.verb;
        // Where nobody reads a hint: the first steps of a login, the
        // question `git` asks for a credential, and what a command is
        // started with.
        if matches!(
            verb,
            Verb::Health {}
                | Verb::Challenge {}
                | Verb::Login { .. }
                | Verb::Logout {}
                | Verb::ForgeCredential { .. }
                | Verb::SecretEnv { .. }
        ) {
            return None;
        }
        let caller = self.identify(credentials).ok()?;
        let Caller::Seat { grant, .. } = &caller else {
            return None;
        };
        let shop = open(&self.projects, &mut self.tokens, &grant.seat.project).ok()?;
        let engine = &shop.engine;
        // What the response says itself is not said twice.
        let refused_with =
            |code: ErrorCode| matches!(response, Response::Refused(error) if error.code == code);
        let mut hints = Vec::new();

        // First, so that nothing pushes it out: a Session the Slayer sits
        // at may have no tool held back from it, and its role's text may
        // be long gone from its view.
        if matches!(verb, Verb::Brief { .. }) && seated(&shop, &caller) {
            hints.push(Hint::Limits {});
        }

        match engine.may_work(&grant.session, now) {
            Ok(()) | Err(NoWork::Unknown { .. }) => {}
            Err(_) if matches!(verb, Verb::MayWork {}) => {}
            Err(NoWork::NoBrief { .. }) => {
                if !matches!(verb, Verb::Brief { .. }) && !refused_with(ErrorCode::NoSession) {
                    hints.push(Hint::NoBrief {});
                }
            }
            Err(why) => {
                let why = ApiError::from(why);
                if !refused_with(why.code) {
                    hints.push(Hint::Stopped { why });
                }
            }
        }

        let owned = grant.seat.bead.as_ref().and_then(|bead| {
            let owner = engine.store().show(bead).ok()?.owner?;
            (owner.seat == grant.seat).then_some((bead, owner))
        });
        if let Some((bead, owner)) = owned {
            let left = owner
                .lease_until
                .unix_millis()
                .saturating_sub(now.unix_millis());
            if u128::from(left) <= shop.config.lease.as_millis() / LEASE_PARTS {
                hints.push(Hint::LeaseEnds {
                    bead: bead.clone(),
                    claim: owner.claim,
                    until: owner.lease_until,
                });
            }
        }

        // The home view and the inbox show the mail themselves.
        if !matches!(verb, Verb::Home {} | Verb::Inbox {})
            && let Ok(mail) = engine.inbox(&grant.seat)
            && !mail.is_empty()
        {
            let waiting = u32::try_from(mail.len()).unwrap_or(u32::MAX);
            hints.push(Hint::Mail { waiting });
        }

        hints.truncate(MAX_HINTS);
        Some(hints)
    }
}
