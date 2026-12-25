//! Post: an addressed, durable message between seats. It is an addressed
//! comment on the bead it concerns; mail without a subject goes on the
//! tracker bead of the Project. The inbox of a seat is a view over those
//! comments, and what the seat has handled is marked in the ledger.

use std::collections::BTreeMap;

use maykr_core::{
    Actor, BeadError, BeadFilter, BeadId, BeadStore, Change, ChangeSeq, Comment, Forge, Gate,
    InboxKind, Intent, Ledger, LedgerState, Mux, Reaction, ReactionIntent, RuleId, SeatAddress,
    SummonId, Timestamp,
};

use crate::{Engine, EngineError};

/// The rule id in the id of a summon that no rule gave: the daemon wakes a
/// seat whose session ended while mail for it was not handled.
pub const MAIL_RULE: &str = "unhandled-mail";

/// Why such a summon wakes its seat. It goes into the brief.
const MAIL_REASON: &str = "Your seat has mail that is not handled.";

/// The command that sends a seat a post about a bead, for a notice or a
/// view that says what to do. `what` stands where the text goes.
pub(crate) fn post_command(seat: &SeatAddress, what: &str, about: &BeadId) -> String {
    format!("maykr post {seat} \"<{what}>\" --about {about}")
}

/// What a seat is told in such a post when nobody asked anything.
pub(crate) const WHAT_TO_DO: &str = "what it shall do";

/// A post, as the seat it is addressed to sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    /// The number of the change that added the comment. It names the mail:
    /// to acknowledge it and to reply to it.
    pub id: ChangeSeq,
    /// The bead it concerns: the bead the comment is on.
    pub about: BeadId,
    pub from: Actor,
    pub to: SeatAddress,
    pub at: Timestamp,
    pub text: String,
}

impl<S: BeadStore, M: Mux, L: Ledger, G: Gate, F: Forge> Engine<S, M, L, G, F> {
    /// Sends a post: an addressed comment by the sender on the bead it
    /// concerns, or on the tracker bead when it concerns none. It goes
    /// through the write guard as the sender. Gives the number that names
    /// the mail.
    ///
    /// Nothing is woken here. The comment is a change like any other: the
    /// next pump reads it and the rule for addressed comments wakes the
    /// addressee, and nobody else. A post that is sent again because the
    /// answer to the first was lost is stored twice: mail may come twice,
    /// never not at all.
    pub fn post(
        &mut self,
        from: &Actor,
        to: &SeatAddress,
        about: Option<&BeadId>,
        text: &str,
        now: Timestamp,
    ) -> Result<ChangeSeq, EngineError> {
        if let Err(why) = self.fits(to)? {
            return Err(EngineError::NoSuchSeat {
                seat: to.clone(),
                why,
            });
        }
        let bead = match about {
            Some(bead) => bead.clone(),
            None => self.tracker()?.ok_or(EngineError::NoTracker)?,
        };
        self.store.comment(from, &bead, Some(to), text, now)?;
        // The daemon is the only writer: the last comment is this one.
        let comments = self.store.show(&bead)?.comments;
        let Some(posted) = comments.last() else {
            return Err(EngineError::Store(BeadError::Unavailable {
                reason: format!("the comment on {bead} is not there after it was added"),
            }));
        };
        Ok(posted.seq)
    }

    /// Replies to a comment: a post to its author, on the same bead. A
    /// reply to the Slayer is a comment to nobody, and a reply in the
    /// Inbox.
    pub fn reply(
        &mut self,
        from: &Actor,
        mail: ChangeSeq,
        text: &str,
        now: Timestamp,
    ) -> Result<ChangeSeq, EngineError> {
        let Some((about, author)) = self.comment(mail)? else {
            return Err(EngineError::NoSuchMail { mail });
        };
        match author {
            Actor::Seat { seat, .. } => self.post(from, &seat, Some(&about), text, now),
            // The Slayer has no seat to wake: the reply is a comment on the
            // bead, and the bead goes into the Inbox.
            Actor::Slayer => {
                self.store.comment(from, &about, None, text, now)?;
                let comments = self.store.show(&about)?.comments;
                let seq = comments.last().map_or(mail, |comment| comment.seq);
                self.notify(&about, InboxKind::Reply, &format!("{from}: {text}"), now)?;
                Ok(seq)
            }
            Actor::Daemon => Err(EngineError::NoAuthor { mail }),
        }
    }

    /// The mail of a seat that it has not handled, oldest first.
    pub fn inbox(&self, seat: &SeatAddress) -> Result<Vec<Mail>, EngineError> {
        let state = self.ledger.load()?;
        Ok(self.unhandled(&state, seat)?)
    }

    /// Marks a mail as handled by the seat it is addressed to: done with,
    /// not merely delivered or read. A seat that acknowledges and then dies
    /// has lost the mail, so it acknowledges when the work the mail asks
    /// for is on a bead. Acknowledging twice is harmless.
    pub fn ack(
        &mut self,
        seat: &SeatAddress,
        mail: ChangeSeq,
        _now: Timestamp,
    ) -> Result<(), EngineError> {
        let mut state = self.ledger.load()?;
        let addressed = self.mail_of(seat)?.iter().any(|held| held.id == mail);
        if !addressed {
            return Err(EngineError::NoSuchMail { mail });
        }
        if state.handled.entry(seat.clone()).or_default().insert(mail) {
            self.ledger.save(&state)?;
        }
        Ok(())
    }

    /// The bead and the author of the comment a change number names.
    pub(crate) fn comment(&self, seq: ChangeSeq) -> Result<Option<(BeadId, Actor)>, BeadError> {
        for bead in self.store.list(&BeadFilter::default())? {
            if let Some(comment) = bead.comments.iter().find(|comment| comment.seq == seq) {
                return Ok(Some((bead.id, comment.author.clone())));
            }
        }
        Ok(None)
    }

    /// Every comment addressed to a seat, oldest first.
    fn mail_of(&self, seat: &SeatAddress) -> Result<Vec<Mail>, BeadError> {
        let mut mail = Vec::new();
        for bead in self.store.list(&BeadFilter::default())? {
            for comment in bead.comments {
                if comment.to.as_ref() == Some(seat) {
                    mail.push(Mail {
                        id: comment.seq,
                        about: bead.id.clone(),
                        from: comment.author,
                        to: seat.clone(),
                        at: comment.at,
                        text: comment.text,
                    });
                }
            }
        }
        mail.sort_by_key(|mail| mail.id);
        Ok(mail)
    }

    /// The mail of a seat that the ledger does not mark as handled.
    pub(crate) fn unhandled(
        &self,
        state: &LedgerState,
        seat: &SeatAddress,
    ) -> Result<Vec<Mail>, BeadError> {
        let mut mail = self.mail_of(seat)?;
        if let Some(handled) = state.handled.get(seat) {
            mail.retain(|mail| !handled.contains(&mail.id));
        }
        Ok(mail)
    }

    /// The bead of a seat closed: nobody is woken for the mail of that seat
    /// any more. A closing waits for no mail, a landing neither, so there
    /// may be mail nobody has handled, also under a session that was just
    /// woken for it and has read nothing yet. The mail is kept, and the
    /// Slayer is told once; what the seat was given up on for is told
    /// already.
    pub(crate) fn tell_of_unread(
        &self,
        state: &mut LedgerState,
        closed: &Change,
        now: Timestamp,
    ) -> Result<(), BeadError> {
        let of_bead = |seat: &SeatAddress| seat.bead.as_ref() == Some(&closed.bead);
        let mut seats: BTreeMap<SeatAddress, (usize, &Comment)> = BTreeMap::new();
        let beads = self.store.list(&BeadFilter::default())?;
        for comment in beads.iter().flat_map(|bead| &bead.comments) {
            let Some(to) = comment.to.as_ref().filter(|to| of_bead(to)) else {
                continue;
            };
            let handled = state.handled.get(to);
            if handled.is_some_and(|handled| handled.contains(&comment.seq)) {
                continue;
            }
            let (count, newest) = seats.entry(to.clone()).or_insert((0, comment));
            *count += 1;
            if comment.seq > newest.seq {
                *newest = comment;
            }
        }
        for (seat, (count, newest)) in seats {
            let given_up = state.mail_woken.get(&seat) == Some(&newest.seq)
                && !state.intents.keys().any(|id| *id.seat() == seat);
            if given_up {
                continue;
            }
            let notice = Reaction::NotifySlayer {
                bead: closed.bead.clone(),
                kind: InboxKind::Notice,
            };
            let why = format!(
                "{} closed with mail to {seat} that was not handled: {count}, the last from {}. \
                 It is kept, and nobody is woken for it any more.",
                closed.bead, newest.author
            );
            let intent = ReactionIntent::new(closed.seq, notice, why, now);
            if !state.reactions.contains(&intent) {
                state.reactions.push(intent);
            }
        }
        Ok(())
    }

    /// Puts a summon into the state for a seat whose session has ended
    /// while mail for it is not handled.
    ///
    /// A seat that a wake is on its way to already gets none: the brief of
    /// that wake carries the mail. And a seat is woken once for the same
    /// mail: when its newest mail is the one it was last woken for, the
    /// Slayer gets a notice instead and the chain ends.
    pub(crate) fn wake_for_mail(
        &self,
        state: &mut LedgerState,
        seat: &SeatAddress,
        now: Timestamp,
    ) {
        let Ok(mail) = self.unhandled(state, seat) else {
            return;
        };
        let Some(newest) = mail.last() else {
            state.mail_woken.remove(seat);
            return;
        };
        let on_its_way =
            |(id, intent): (&SummonId, &Intent)| id.seat() == seat && intent.refused.is_none();
        if state.intents.iter().any(on_its_way) {
            return;
        }
        if state.mail_woken.get(seat) == Some(&newest.id) {
            let notice = Reaction::NotifySlayer {
                bead: newest.about.clone(),
                kind: InboxKind::Notice,
            };
            let known = |held: &ReactionIntent| held.change == newest.id && held.reaction == notice;
            if !state.reactions.iter().any(known) {
                let why = format!(
                    "The session of {seat} ended again without handling its mail. \
                     Nobody wakes the seat for that mail a second time."
                );
                let intent = ReactionIntent::new(newest.id, notice, why, now);
                state.reactions.push(intent);
            }
            return;
        }
        let Ok(rule) = MAIL_RULE.parse::<RuleId>() else {
            return;
        };
        state.mail_woken.insert(seat.clone(), newest.id);
        let id = SummonId::new(newest.id, &rule, seat);
        let intent = Intent::new(newest.about.clone(), MAIL_REASON, now);
        state.intents.insert(id, intent);
    }
}
