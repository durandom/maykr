//! What `maykrd check` says about the pager: whether one is asked, with a
//! key that is fit for it, and whether an incident would wake anybody.
//! The pager itself is not asked.

use std::collections::BTreeSet;

use maykr_core::rule::{Rule, RuleSet};
use maykr_core::{ActorKind, BeadKind, ChangeName, ProjectKey};
use maykr_daemon::alarms::{self, ALARMS};
use maykr_daemon::{Home, files};
use maykr_pager_pagerduty::PagerDuty;

use crate::check::{Report, Status, check_key};
use crate::rest::known;

/// The field the daemon sets once for each ring of an incident.
const RINGS: &str = "metadata.alarm.rang";

pub fn check(home: &Home, configured: &[ProjectKey], report: &mut Report) {
    let before = report.problems();
    let plan = match alarms::load(home) {
        Ok(Some(plan)) => plan,
        Ok(None) => {
            report.fix(
                Status::Note,
                ALARMS,
                "it is not there: no pager is asked, and no incident gets a bead",
                "to have one asked, write it: api, key and one [services.<id>] with project for each service",
            );
            return;
        }
        Err(error) => {
            report.fix(Status::Wrong, ALARMS, error, "correct the file");
            return;
        }
    };
    if let Err(error) = PagerDuty::new(&plan.api, &plan.key) {
        report.fix(Status::Wrong, ALARMS, error, "correct the file");
        return;
    }
    check_key(ALARMS, &plan.key, "a read-only key of the pager", report);
    for (service, project) in &plan.services {
        if !configured.contains(project) {
            report.fix(
                Status::Wrong,
                ALARMS,
                format!(
                    "the service {service} is for the project {project}, which is not configured"
                ),
                format!("name another project in {ALARMS}, or configure this one"),
            );
        }
    }
    for project in plan.services.values().collect::<BTreeSet<_>>() {
        // Files that cannot be read are named with their Project.
        if files::load(home, project, &known()).is_ok_and(|files| !hears(&files.rules)) {
            report.fix(
                Status::Wrong,
                ALARMS,
                format!("the rules of the project {project} know no alarm: an incident gets a bead there and wakes nobody"),
                format!("copy the rule `alarm` from crates/maykr-core/src/rule/default.toml of maykr into its {}", files::RULES),
            );
        }
    }
    if report.problems() == before {
        let (api, count) = (&plan.api, plan.services.len());
        let message = format!("{api} is asked; services with a project: {count}");
        report.add(Status::Ok, ALARMS, message);
    }
}

/// Whether a rule reacts when an incident rings.
fn hears(rules: &RuleSet) -> bool {
    let hears = |rule: &Rule| {
        rule.on.change == ChangeName::FieldSet
            && rule.on.field.as_deref().is_none_or(|field| field == RINGS)
            && rule.by.contains(&ActorKind::System)
            && (rule.bead.kinds.is_empty() || rule.bead.kinds.contains(&BeadKind::Bug))
    };
    rules.rules().iter().any(hears)
}
