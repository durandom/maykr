//! What to do after a daemon did not answer in time: for every verb, how
//! to find out what became of it by a command that is safe to ask again.

use maykr_api::Verb;
use maykr_core::protocol::ADOPTED;

/// What became of a request nobody answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum After {
    /// Asking changed nothing: the same command may be run again.
    AskAgain,
    /// This command shows whether it was done. It only reads.
    Look { command: String, shows: String },
    /// Nothing shows whether it was done, and it need not be known: done
    /// twice, it comes to the same.
    Twice { comes_to: String },
    /// This command shows how far it came, and the same command again does
    /// the rest: it does nothing twice.
    GoOn { command: String, shows: String },
}

fn look(command: impl Into<String>, shows: &str) -> After {
    After::Look {
        command: command.into(),
        shows: shows.to_owned(),
    }
}

/// Every verb is named: a new one must say how its caller finds out.
pub fn after(verb: &Verb) -> After {
    match verb {
        Verb::Health {}
        | Verb::Challenge {}
        | Verb::LoginList {}
        | Verb::Home {}
        | Verb::MayWork {}
        | Verb::Inbox {}
        | Verb::Show { .. }
        | Verb::List { .. }
        | Verb::Ready { .. }
        | Verb::Waits { .. }
        | Verb::Changes { .. }
        | Verb::History { .. }
        | Verb::Briefing {}
        | Verb::ForgeCredential { .. }
        | Verb::SecretList {}
        | Verb::SecretEnv { .. }
        | Verb::Preview { .. }
        | Verb::ExplainSteering { .. }
        | Verb::ExplainRule { .. }
        | Verb::ProjectList {}
        | Verb::WorktreeShow { .. }
        | Verb::Sessions {}
        | Verb::SessionShow { .. }
        | Verb::SessionSwitch { .. }
        | Verb::Openings {}
        | Verb::OnboardLook { .. }
        | Verb::ToolList {}
        | Verb::ToolCheck { .. }
        // Fetching a brief twice gives the same brief.
        | Verb::Brief { .. } => After::AskAgain,
        Verb::Login { .. } => look(
            "login",
            "a new challenge: this one is used up, and a login nobody holds opens nothing",
        ),
        Verb::Logout {} | Verb::LogoutEverywhere {} => look(
            "login list",
            "the logins that live; a refusal with the code dead_token says this one has ended",
        ),
        Verb::Report { .. } | Verb::Release { .. } => look(
            "may-work",
            "whether this session still works; a refusal says it was done",
        ),
        Verb::Renew { .. } => look("may-work", "whether the bead is still yours"),
        Verb::Ack { .. } => look("inbox", "the mail that is not handled"),
        Verb::Post { .. } | Verb::Reply { .. } => look("changes", "the post, if it was sent"),
        Verb::Ask { about: bead, .. }
        | Verb::Notify { bead, .. }
        | Verb::Answer { decision: bead, .. }
        | Verb::Decided { decision: bead, .. }
        | Verb::Update { bead, .. }
        | Verb::Move { bead, .. }
        | Verb::Comment { bead, .. }
        | Verb::LabelAdd { bead, .. }
        | Verb::LabelRemove { bead, .. }
        | Verb::DepAdd { bead, .. }
        | Verb::DepRemove { bead, .. }
        | Verb::Assign { bead, .. }
        | Verb::Close { bead }
        | Verb::Reopen { bead } => look(format!("show {bead}"), "the bead as it is now"),
        Verb::Land { bead, .. } => After::GoOn {
            command: format!("show {bead}"),
            shows: "the bead as it is now, closed when its head landed".to_owned(),
        },
        Verb::Dismiss { .. } => look("notify list", "what is still in the Inbox"),
        Verb::SecretSet { .. } => look("secret list", "when its value was set"),
        Verb::Create { .. } => look("list", "the bead, if it was made"),
        Verb::Apply { .. } => look("changes", "the change, if it was made"),
        Verb::ProjectDeclare {
            project,
            backlog: Some(_),
            ..
        }
        | Verb::ProjectAdopt { project, .. } => After::GoOn {
            command: format!("list --label {ADOPTED} --project {project}"),
            shows: "the old beads that came over".to_owned(),
        },
        Verb::ProjectAdd { .. } | Verb::ProjectDeclare { .. } => {
            look("project list", "the Project, if it was added")
        }
        Verb::WorktreeDiscard { seat, .. } => look(
            format!("worktree show {seat}"),
            "the worktree; a refusal with the code no_worktree says it is gone",
        ),
        Verb::ToolUpgrade { .. } => look("tool list", "the version in use"),
        // There is no list of the seats the Slayer filled to look at.
        Verb::SeatTake { .. } => After::Twice {
            comes_to: "a second take from the same terminal gives a new token and ends the old one"
                .to_owned(),
        },
        Verb::SeatLeave { .. } => After::Twice {
            comes_to: "a seat that is neither taken by hand nor opened stays as it is".to_owned(),
        },
        Verb::SeatOpen { .. } => After::Twice {
            comes_to: "a session that is open is not opened twice, and the answer says where it is"
                .to_owned(),
        },
        Verb::OnboardOpen { .. } => look(
            "session list",
            "the onboarding session, if it was opened: `onboard@<key>`",
        ),
        Verb::OnboardClose { key } => look(
            "session list",
            &format!("whether onboard@{key} is still there"),
        ),
    }
}
