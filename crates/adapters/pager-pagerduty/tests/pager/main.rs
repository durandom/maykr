//! The adapter against a stand-in for the pager on this host: the contract
//! every pager passes, what goes over the line, and what an error says.

mod standin;

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use maykr_core::{Incident, IncidentStatus, Pager, PagerError};
use maykr_pager_pagerduty::PagerDuty;
use maykr_testkit::FakePager;
use maykr_testkit::pager_contract::PagerBench;
use serde_json::{Value, json};
use standin::{Standin, Trouble, a_key, written};

/// A key in a file of its own that goes with this value.
struct KeyFile(PathBuf);

impl KeyFile {
    fn holding(text: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("maykr-pager-key-{}-{n}", std::process::id());
        let file = Self(std::env::temp_dir().join(name));
        let _ = fs::remove_file(&file.0);
        file.write(text);
        file
    }

    fn write(&self, text: &str) {
        let mut options = fs::OpenOptions::new();
        let options = options.write(true).create(true).truncate(true).mode(0o600);
        let mut open = options.open(&self.0).expect("a key file");
        std::io::Write::write_all(&mut open, text.as_bytes()).expect("written");
    }

    fn mode(&self, mode: u32) {
        fs::set_permissions(&self.0, fs::Permissions::from_mode(mode)).expect("a mode");
    }
}

impl Drop for KeyFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The adapter, the pager it asks, and the key between them.
struct Bench {
    key: String,
    file: KeyFile,
    standin: Standin,
    pager: PagerDuty,
}

impl Bench {
    fn new() -> Self {
        let key = a_key();
        let file = KeyFile::holding(&format!("{key}\n"));
        let standin = Standin::start(&key);
        let pager = PagerDuty::new(standin.address(), &file.0).expect("an address");
        Self {
            key,
            file,
            standin,
            pager,
        }
    }

    /// The ids of the open list.
    fn listed(&self) -> Vec<String> {
        let open = self.pager.open().expect("a list");
        open.iter()
            .map(|incident| incident.id.to_string())
            .collect()
    }

    fn says(&self, status: u16, body: impl Into<String>) {
        let says = Trouble::Says(status, String::new(), body.into());
        self.standin.trouble(Some(says));
    }
}

impl PagerBench for Bench {
    fn pager(&self) -> &dyn Pager {
        &self.pager
    }

    fn put(&mut self, incident: Incident) {
        self.standin.put(&incident);
    }

    fn break_off(&mut self) {
        self.standin.trouble(Some(Trouble::BreaksOff));
    }

    fn refuse_the_key(&mut self) {
        self.standin.takes(&a_key());
    }

    fn cut_off(&mut self) {
        self.standin.trouble(Some(Trouble::HangsUp));
    }
}

maykr_testkit::pager_contract!(|| Box::new(Bench::new()));

fn rings(number: u32) -> Incident {
    FakePager::sample(&format!("QTEST{number:03}"), IncidentStatus::Triggered)
}

/// Whether the answer was not all of it, or nothing that can be read.
fn is_incomplete<T: std::fmt::Debug>(answer: &Result<T, PagerError>) -> bool {
    matches!(answer, Err(PagerError::Incomplete { .. }))
}

// What it asks for.

#[test]
fn an_open_incident_older_than_a_month_is_asked_for() {
    let b = Bench::new();
    b.standin.put_old(&rings(1));
    b.standin.put(&rings(2));
    assert_eq!(b.listed(), ["QTEST001", "QTEST002"]);
}

#[test]
fn the_list_is_asked_for_what_rings_and_what_is_taken_and_not_for_what_is_over() {
    let b = Bench::new();
    b.standin.put(&rings(1));
    b.pager.open().unwrap();
    let asked = b.standin.asked();
    // Unasked, the pager gives what is over too: all of it, of every year.
    assert_eq!(asked[0].values("statuses[]"), ["triggered", "acknowledged"]);
    assert_eq!(asked[0].values("date_range"), ["all"]);
    assert_eq!(asked[0].values("limit"), ["100"]);
    assert_eq!(asked[0].values("offset"), ["0"]);
    assert_eq!(asked[0].query.len(), 5, "and for nothing else");
}

#[test]
fn a_list_in_pages_is_read_to_its_end_or_refused() {
    let b = Bench::new();
    for number in 0..250 {
        b.standin.put(&rings(number));
    }
    assert_eq!(b.listed().len(), 250);
    let asked = b.standin.asked();
    let offsets: Vec<&str> = asked.iter().flat_map(|one| one.values("offset")).collect();
    assert_eq!(offsets, ["0", "100", "200"]);

    // A page that is always full with more to come: no list is that long.
    b.says(200, full_page().to_string());
    let open = b.pager.open();
    assert!(is_incomplete(&open), "{open:?}");
    let asked = b.standin.asked();
    assert_eq!(asked.len(), 3 + 100);
    assert_eq!(asked.last().unwrap().values("offset"), ["9900"]);
    // One that has more to come and nothing to show is asked once.
    let empty = json!({ "incidents": [], "more": true });
    b.says(200, empty.to_string());
    let open = b.pager.open();
    assert!(is_incomplete(&open), "{open:?}");
    assert_eq!(b.standin.asked().len(), 3 + 100 + 1);
    // One that breaks off is told apart from one that makes no sense.
    b.standin.trouble(Some(Trouble::BreaksOff));
    let reason = "it broke off".to_owned();
    assert_eq!(b.pager.open(), Err(PagerError::Incomplete { reason }));
}

/// A page that is not the last one.
fn full_page() -> Value {
    let page: Vec<Value> = (0..100).map(|number| written(&rings(number))).collect();
    json!({ "incidents": page, "more": true })
}

#[test]
fn an_incident_on_two_pages_is_taken_once() {
    let b = Bench::new();
    for number in 0..150 {
        b.standin.put(&rings(number));
    }
    // While the second page is asked for, the last of the first moves on.
    b.standin.slips_in(&rings(999));
    let mut listed = b.listed();
    assert_eq!(listed.len(), 150);
    listed.sort();
    listed.dedup();
    assert_eq!(listed.len(), 150, "each once");
}

#[test]
fn the_adapter_only_reads() {
    let b = Bench::new();
    b.standin.put(&rings(1));
    b.pager.open().unwrap();
    b.pager.incident(&rings(1).id).unwrap();
    b.pager.incident(&rings(2).id).unwrap();
    let asked = b.standin.asked();
    let paths: Vec<&str> = asked.iter().map(|one| one.path.as_str()).collect();
    assert_eq!(
        paths,
        ["/incidents", "/incidents/QTEST001", "/incidents/QTEST002"]
    );
    for one in &asked {
        assert_eq!((one.method.as_str(), one.body.as_str()), ("GET", ""));
        assert_eq!(
            one.header("accept"),
            "application/vnd.pagerduty+json;version=2"
        );
        // The key is in one header and nowhere else.
        assert_eq!(
            one.header("authorization"),
            format!("Token token={}", b.key)
        );
        let rest = one
            .headers
            .iter()
            .filter(|(name, _)| name != "authorization");
        let shown = format!(
            "{:?} {:?} {:?}",
            one.path,
            one.query,
            rest.collect::<Vec<_>>()
        );
        assert!(!shown.contains(&b.key), "{shown}");
    }
}

// What it takes for an answer.

#[test]
fn an_answer_that_is_no_list_is_not_taken_for_an_empty_one() {
    let whole = written(&rings(1));
    let without = |name: &str| {
        let mut incident = whole.clone();
        incident.as_object_mut().unwrap().remove(name);
        json!({ "incidents": [incident], "more": false })
    };
    let with = |name: &str, value: Value| {
        let mut incident = whole.clone();
        incident[name] = value;
        json!({ "incidents": [incident], "more": false })
    };
    let b = Bench::new();
    b.says(
        200,
        json!({ "incidents": [whole], "more": false }).to_string(),
    );
    assert_eq!(b.pager.open(), Ok(vec![rings(1)]), "this one is whole");
    for said in [
        json!({}),
        json!({ "incidents": [whole] }),
        json!({ "incidents": null, "more": false }),
        without("id"),
        without("status"),
        without("service"),
        without("last_status_change_at"),
        with("id", json!("../users")),
        with("status", json!("asleep")),
        with("last_status_change_at", json!("")),
    ] {
        b.says(200, said.to_string());
        let open = b.pager.open();
        assert!(is_incomplete(&open), "{said}: {open:?}");
    }
    for said in ["", "<html>Sign in to the network</html>", "null", "[]"] {
        b.says(200, said);
        let open = b.pager.open();
        assert!(is_incomplete(&open), "{said}: {open:?}");
        let one = b.pager.incident(&rings(1).id);
        assert!(is_incomplete(&one), "{said}: {one:?}");
    }
    // About another one than was asked for.
    b.says(200, json!({ "incident": whole }).to_string());
    let one = b.pager.incident(&rings(2).id);
    assert!(is_incomplete(&one), "{one:?}");
    // Longer than any page is, and whole all the same: it is not read to
    // its end, so nobody knows what it would have said.
    let empty = json!({ "incidents": [], "more": false });
    b.says(200, format!("{empty}{}", " ".repeat(5 * 1024 * 1024)));
    let reason = "it is too long".to_owned();
    assert_eq!(b.pager.open(), Err(PagerError::Incomplete { reason }));
}

#[test]
fn an_incident_that_lacks_what_nobody_needs_is_taken_all_the_same() {
    let b = Bench::new();
    let bare = |title: Value| {
        json!({
            "id": "QTEST001",
            "status": "triggered",
            "last_status_change_at": "2026-12-24T20:11:05Z",
            "service": { "id": "PTEST01" },
            "title": title,
            "summary": "[#43] disk full",
            "incident_number": null,
        })
    };
    // Without a title there is the summary, with the number in it.
    for (title, taken) in [
        (json!("disk full"), "disk full"),
        (json!(""), "[#43] disk full"),
        (json!(null), "[#43] disk full"),
    ] {
        b.standin.put_raw(bare(title));
        let one = b.pager.incident(&rings(1).id).unwrap().expect("one");
        assert_eq!(one.title, taken);
        assert_eq!((one.number, one.urgency.as_str()), (0, ""));
        assert_eq!(b.listed(), ["QTEST001"]);
    }
}

#[test]
fn an_answer_that_says_no_is_no_answer() {
    let b = Bench::new();
    b.standin.put(&rings(1));
    for status in [201, 204, 301, 400, 402, 429, 500, 503] {
        b.says(status, "");
        for answer in [
            b.pager.open().map(|_| ()),
            b.pager.incident(&rings(1).id).map(|_| ()),
        ] {
            let Err(PagerError::Unreachable { reason }) = answer else {
                panic!("{status}: {answer:?}");
            };
            assert!(reason.contains(&status.to_string()), "{reason}");
        }
    }
    // A list that is not there is no empty list, as an incident is none.
    b.says(404, "");
    let open = b.pager.open();
    assert!(
        matches!(open, Err(PagerError::Unreachable { .. })),
        "{open:?}"
    );
    for status in [401, 403] {
        b.says(status, "");
        let open = b.pager.open();
        assert!(
            matches!(open, Err(PagerError::KeyRefused { .. })),
            "{open:?}"
        );
    }
}

#[test]
fn a_redirect_is_not_followed() {
    let b = Bench::new();
    // Where it points nobody may be asked: the key would go there.
    let elsewhere = Standin::start(&b.key);
    let location = format!("Location: {}/incidents\r\n", elsewhere.address());
    for status in [301, 302, 307, 308] {
        let says = Trouble::Says(status, location.clone(), String::new());
        b.standin.trouble(Some(says));
        let open = b.pager.open();
        assert!(
            matches!(open, Err(PagerError::Unreachable { .. })),
            "{open:?}"
        );
    }
    assert!(elsewhere.asked().is_empty());
}

#[test]
fn a_pager_that_takes_too_long_is_not_waited_for() {
    let mut b = Bench::new();
    let moment = Duration::from_millis;
    b.pager = b.pager.with_patience(moment(300), moment(400));
    let begun = Instant::now();
    b.standin.trouble(Some(Trouble::Silent));
    let open = b.pager.open();
    assert!(
        matches!(open, Err(PagerError::Unreachable { .. })),
        "{open:?}"
    );
    // Every page comes in time, and one follows the other.
    b.standin.slow(moment(100));
    b.says(200, full_page().to_string());
    let open = b.pager.open();
    assert!(is_incomplete(&open), "{open:?}");
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(4), "{took:?}");
}

// The key.

#[test]
fn a_key_file_others_can_read_is_refused() {
    let b = Bench::new();
    let refused = || match b.pager.open() {
        Err(PagerError::KeyRefused { reason }) => reason,
        other => panic!("it asks with that key: {other:?}"),
    };
    for mode in [0o640, 0o604, 0o620, 0o660, 0o644, 0o601] {
        b.file.mode(mode);
        assert!(refused().contains("others"), "{mode:o}");
    }
    b.file.mode(0o600);
    for text in ["", "\n", "two words", "a\nb", "k\u{e4}y", &"x".repeat(5000)] {
        b.file.write(text);
        refused();
    }
    let path = b.file.0.clone();
    fs::remove_file(&path).unwrap();
    refused();
    fs::create_dir(&path).unwrap();
    b.file.mode(0o700);
    refused();
    fs::remove_dir(&path).unwrap();
    assert!(b.standin.asked().is_empty(), "the pager was not asked");

    // Put right, it is read again.
    b.file.write(&b.key);
    assert_eq!(b.pager.open(), Ok(vec![]));
}

#[test]
fn no_error_holds_the_key() {
    let b = Bench::new();
    let said = "words of the pager";
    let mut shown = vec![format!("{:?}", b.pager)];
    let mut ask = |trouble: Option<Trouble>| {
        b.standin.trouble(trouble);
        for error in [
            b.pager.open().expect_err("no list"),
            b.pager.incident(&rings(1).id).expect_err("no answer"),
        ] {
            shown.push(format!("{error} {error:?}"));
        }
    };
    for status in [200, 302, 401, 403, 500] {
        ask(Some(Trouble::Says(status, String::new(), said.to_owned())));
    }
    ask(Some(Trouble::HangsUp));
    b.standin.takes(&a_key());
    ask(None);
    b.file.mode(0o644);
    ask(None);
    // Nobody listens there: the port was just given back.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let nobody = format!("http://{}", free.local_addr().unwrap());
    drop(free);
    b.file.mode(0o600);
    let pager = PagerDuty::new(&nobody, &b.file.0).unwrap();
    let error = pager.open().expect_err("nobody answers");
    shown.push(format!("{error} {error:?}"));

    assert_eq!(shown.len(), 1 + 8 * 2 + 1);
    for text in &shown {
        assert!(!text.contains(&b.key), "{text}");
        assert!(!text.contains(said), "{text}");
    }
    // Where it was asked is nothing for a log either.
    for text in &shown[1..] {
        assert!(!text.contains("127.0.0.1"), "{text}");
    }
}

#[test]
fn the_key_goes_out_over_tls_or_to_this_host_and_nowhere_else() {
    let file = KeyFile::holding("never read");
    for good in [
        "https://api.pager.example",
        "https://pager.example:8443",
        "http://127.0.0.1:4821",
    ] {
        assert!(PagerDuty::new(good, &file.0).is_ok(), "{good}");
    }
    for bad in [
        "http://api.pager.example",
        "http://127.0.0.1",
        "http://127.0.0.1:80/path",
        "http://127.0.0.1:80@pager.example",
        "http://localhost:80",
        "https://",
        "https://user:pass@pager.example",
        "https://api.pager.example/",
        "https://api.pager.example?x",
        "api.pager.example",
        "",
    ] {
        assert!(PagerDuty::new(bad, &file.0).is_err(), "{bad}");
    }
}
