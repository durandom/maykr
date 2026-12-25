//! The intake of the pager: which incidents there are outside, and which
//! Project they are for.
//!
//! ```text
//! <config>/alarms.toml
//!     api = "https://api.pager.example"     where the pager answers for the
//!                                           account: there is no default
//!     key = "/srv/maykr/keys/pager.key"     a file for its owner alone
//!
//!     [services.PTEST01]                    one table for each service, by
//!     project = "widget"                    its id at the pager
//! ```
//!
//! Without the file no pager is asked.
//!
//! The pager is asked when the daemon starts and every five minutes after
//! that, on a thread of its own: one that hangs costs nobody else a moment.
//! Before a look the daemon reads which incidents have an open bead. One
//! that is gone from the pager's list is asked for by its id, because only
//! what the pager says of it ends it: a look that failed ends nothing.
//!
//! What came back is written down one incident per turn of the daemon
//! (`Daemon::heed`), and everything again with every look. So a daemon that
//! is killed loses nothing, and what a store did not take it takes later.
//!
//! What is remembered here is only how many looks in a row brought nothing,
//! and what the Slayer was told. A daemon that starts anew counts anew.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use maykr_core::{Incident, IncidentId, Pager, PagerError, ProjectKey, ServiceId, Timestamp};
use serde::Deserialize;

use crate::backups::passed;
use crate::{FilesError, Home};

/// The name of the file in the configuration tree.
pub const ALARMS: &str = "alarms.toml";

/// How long after a look began the next one is due.
const EVERY: Duration = Duration::from_secs(300);

/// How long a look may take. One that is out for longer counts as one
/// without an answer, and a look that lasts so long asks nothing more.
const LOOK: Duration = Duration::from_secs(60);

/// After how many looks in a row without an answer the Slayer is told.
const MISSES: u32 = 3;

const NO_ANSWER: &str = "The pager gave no whole answer three times in a row. Until it does, no \
                         incident gets a bead and none ends. It is asked again every five minutes.";

const KEY_REFUSED: &str = "The daemon has no key that the pager takes: it is refused, or its file \
                           is not fit for a key. Until that is put right no incident gets a bead \
                           and none ends. alarms.toml names the file, it is read before every \
                           look, and `maykrd check` says whether it is fit.";

/// What the Slayer is told of a service whose incidents have no place.
fn no_project(service: &ServiceId) -> String {
    format!(
        "The pager has an incident of the service {service}, and no Project is there for it. It \
         gets no bead and wakes nobody here. If alarms.toml names none for the service, name one \
         and start the daemon again. If the one it names is not there, add it: `maykr project add`."
    )
}

/// What `alarms.toml` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Where the pager answers.
    pub api: String,
    /// Where the key lies that it is asked with.
    pub key: PathBuf,
    /// Where the incidents of a service are filed.
    pub services: BTreeMap<ServiceId, ProjectKey>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    api: String,
    key: PathBuf,
    #[serde(default)]
    services: BTreeMap<ServiceId, Service>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Service {
    project: ProjectKey,
}

/// Reads the file from the daemon's home. `None`: it is not there, and no
/// pager is asked.
pub fn load(home: &Home) -> Result<Option<Plan>, FilesError> {
    let path = home.config().join(ALARMS);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            let reason = error.to_string();
            return Err(FilesError::Unreadable { path, reason });
        }
    };
    let file: File = match toml::from_str(&text) {
        Ok(file) => file,
        Err(error) => {
            let reason = error.message().to_owned();
            return Err(FilesError::Invalid { path, reason });
        }
    };
    if !file.key.is_absolute() {
        let reason = "key is no absolute path".to_owned();
        return Err(FilesError::Invalid { path, reason });
    }
    let services = file.services.into_iter();
    Ok(Some(Plan {
        api: file.api,
        key: file.key,
        services: services.map(|(id, to)| (id, to.project)).collect(),
    }))
}

/// Incidents with the Project whose bead stands for them.
type Known = Vec<(ProjectKey, IncidentId)>;

/// What a look found.
#[derive(Debug)]
struct Look {
    /// Every incident that is not over.
    open: Vec<Incident>,
    /// Those with an open bead that are not among them, as the pager
    /// answered for each.
    gone: Vec<(ProjectKey, Incident)>,
    /// How many of those it gave no answer for.
    silent: usize,
}

/// One look, on the thread it has for itself. One that has lasted for
/// `patience` asks about no single incident any more.
fn look(pager: &dyn Pager, known: Known, patience: Duration) -> Result<Look, PagerError> {
    let begun = Instant::now();
    let open = pager.open()?;
    let listed: BTreeSet<&IncidentId> = open.iter().map(|incident| &incident.id).collect();
    let (mut gone, mut silent) = (Vec::new(), 0);
    for (project, id) in known {
        if listed.contains(&id) {
            continue;
        }
        let asks = begun.elapsed() < patience;
        match asks.then(|| pager.incident(&id)) {
            Some(Ok(Some(incident))) => gone.push((project, incident)),
            _ => silent += 1,
        }
    }
    Ok(Look { open, gone, silent })
}

/// Where the intake is.
#[derive(Debug)]
enum Stage {
    /// Nothing is under way.
    Resting,
    /// Before a look: the Projects whose open beads are still to be read,
    /// and what was read.
    Reading {
        left: VecDeque<ProjectKey>,
        known: Known,
    },
    /// The pager is being asked.
    Out {
        /// It took too long, and counts as one without an answer.
        late: bool,
    },
    /// After a look: what is still to be written down.
    Filing(VecDeque<(ProjectKey, Incident)>),
}

/// What the daemon has to do for the intake now.
#[derive(Debug)]
pub(crate) enum Next {
    Nothing,
    /// The answer of the pager is not there yet.
    Waits,
    /// Read which incidents have an open bead there (`Alarms::known`).
    Read(ProjectKey),
    File(ProjectKey, Box<Incident>),
    /// A line for the log, and nothing else.
    Say(String),
}

/// The intake. It decides what comes next and asks the pager; the daemon
/// reads the stores and writes to them.
#[derive(Debug)]
pub struct Alarms {
    services: BTreeMap<ServiceId, ProjectKey>,
    looks: mpsc::Sender<Known>,
    seen: mpsc::Receiver<Result<Look, PagerError>>,
    /// When the last look began. One that does not end begins again with
    /// every look that would be due, for the count of those that failed.
    begun: Option<Timestamp>,
    stage: Stage,
    /// How many looks in a row brought nothing.
    missed: u32,
    /// What the Slayer has to hear, and whether they did.
    notices: BTreeMap<String, bool>,
}

impl Alarms {
    /// An intake that asks this pager, on a thread that ends when this
    /// value goes and its last look is done.
    pub fn new(pager: Box<dyn Pager>, services: BTreeMap<ServiceId, ProjectKey>) -> Self {
        let (looks, queue) = mpsc::channel();
        let (tell, seen) = mpsc::channel();
        thread::spawn(move || {
            for known in queue {
                if tell.send(look(&*pager, known, LOOK)).is_err() {
                    return;
                }
            }
        });
        Self {
            services,
            looks,
            seen,
            begun: None,
            stage: Stage::Resting,
            missed: 0,
            notices: BTreeMap::new(),
        }
    }

    /// What comes next. It is given once: what the daemon cannot do then
    /// comes again with the next look.
    pub(crate) fn next(&mut self, now: Timestamp) -> Next {
        if matches!(self.stage, Stage::Resting) {
            if self.begun.is_some_and(|at| !passed(at, now, EVERY)) {
                return Next::Nothing;
            }
            self.begun = Some(now);
            let places: BTreeSet<ProjectKey> = self.services.values().cloned().collect();
            self.stage = Stage::Reading {
                left: places.into_iter().collect(),
                known: Vec::new(),
            };
        }
        match &mut self.stage {
            Stage::Resting => Next::Nothing,
            Stage::Reading { left, known } => {
                if let Some(project) = left.pop_front() {
                    return Next::Read(project);
                }
                // A thread that is gone never answers, and counts as a
                // pager that does not.
                let _ = self.looks.send(std::mem::take(known));
                self.stage = Stage::Out { late: false };
                Next::Waits
            }
            Stage::Out { late } => {
                let late = *late;
                match self.seen.try_recv() {
                    Ok(seen) => self.came_back(seen, late, now),
                    Err(_) => self.still_out(late, now),
                }
            }
            Stage::Filing(left) => match left.pop_front() {
                Some((project, incident)) => Next::File(project, Box::new(incident)),
                None => {
                    self.stage = Stage::Resting;
                    Next::Nothing
                }
            },
        }
    }

    /// The incidents with an open bead in a Project.
    pub(crate) fn known(&mut self, project: &ProjectKey, open: Vec<IncidentId>) {
        if let Stage::Reading { known, .. } = &mut self.stage {
            known.extend(open.into_iter().map(|id| (project.clone(), id)));
        }
    }

    fn still_out(&mut self, late: bool, now: Timestamp) -> Next {
        let span = if late { EVERY } else { LOOK };
        if self.begun.is_some_and(|at| !passed(at, now, span)) {
            return Next::Waits;
        }
        if late {
            self.begun = Some(now);
        }
        self.stage = Stage::Out { late: true };
        self.miss();
        Next::Say("the pager has not answered yet".to_owned())
    }

    fn came_back(&mut self, seen: Result<Look, PagerError>, late: bool, now: Timestamp) -> Next {
        self.stage = Stage::Resting;
        let look = match seen {
            Ok(look) => look,
            Err(error) => {
                if matches!(error, PagerError::KeyRefused { .. }) {
                    self.missed = 0;
                    self.notice(KEY_REFUSED.to_owned());
                } else if !late {
                    // One that is late was counted already.
                    self.miss();
                }
                return Next::Say(error.to_string());
            }
        };
        self.missed = 0;
        self.notices.remove(NO_ANSWER);
        self.notices.remove(KEY_REFUSED);
        let mut left = VecDeque::new();
        for incident in look.open {
            match self.services.get(&incident.service) {
                Some(project) => left.push_back((project.clone(), incident)),
                None => self.without_a_project(&incident.service),
            }
        }
        left.extend(look.gone);
        self.stage = Stage::Filing(left);
        match look.silent {
            0 => self.next(now),
            1 => Next::Say("the pager says nothing of 1 incident with an open bead".to_owned()),
            n => Next::Say(format!(
                "the pager says nothing of {n} incidents with an open bead"
            )),
        }
    }

    fn miss(&mut self) {
        self.missed += 1;
        if self.missed >= MISSES {
            self.notice(NO_ANSWER.to_owned());
        }
    }

    /// Nothing can be filed for this service.
    pub(crate) fn without_a_project(&mut self, service: &ServiceId) {
        self.notice(no_project(service));
    }

    /// Every text once, until what it says is over.
    fn notice(&mut self, text: String) {
        self.notices.entry(text).or_insert(false);
    }

    /// Something the Slayer has to hear and did not yet.
    pub(crate) fn untold(&self) -> Option<String> {
        let mut notices = self.notices.iter();
        let (text, _) = notices.find(|(_, told)| !**told)?;
        Some(text.clone())
    }

    pub(crate) fn told(&mut self, text: &str) {
        if let Some(told) = self.notices.get_mut(text) {
            *told = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use maykr_core::IncidentStatus;
    use maykr_testkit::FakePager;

    use super::*;

    #[test]
    fn a_look_that_took_its_time_asks_about_no_single_incident_any_more() {
        let pager = FakePager::new();
        let over = FakePager::sample("QTEST01", IncidentStatus::Resolved);
        pager.put(over.clone());
        let project: ProjectKey = "widget".parse().expect("a key");
        let known = || vec![(project.clone(), over.id.clone())];

        let late = look(&pager, known(), Duration::ZERO).expect("a list");

        // Nothing is known of it then: its bead stays as it is.
        assert_eq!((late.gone.len(), late.silent), (0, 1));
        assert_eq!(pager.asked(), []);
        // In time it is asked for, and the pager says that it is over.
        let timely = look(&pager, known(), LOOK).expect("a list");
        assert_eq!((timely.gone, timely.silent), (vec![(project, over)], 0));
    }
}
