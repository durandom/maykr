//! A stand-in for the hosted forge, on the loopback of this host alone. It
//! plays what a Session and the daemon need of the real one:
//!
//! - The API call that mints an installation token of an App, by the
//!   forge's documentation: the App proves itself with a JWT, and gets a
//!   token for the repositories and the permissions it names.
//! - The repositories over https, behind the real host name. `git` is told
//!   by its configuration to go through a proxy, which is the stand-in,
//!   and to trust a certificate made for this run. So every address is the
//!   one of the real forge, the credential helper is asked what it is
//!   really asked, and nothing leaves the host: without the proxy there is
//!   no stand-in, and the owner has a name nobody can have on the forge.
//! - The ruleset of the main line: a token of the App does not move it.
//!
//! Every key, certificate and secret is made when the test runs and lies
//! in its throwaway directory. What is a guess about the real forge is
//! marked `GUESS`.

#![allow(dead_code)]

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::{Value, json};

/// The owner of the repositories. No account of the real forge can have
/// two dashes in a row in its name.
pub const OWNER: &str = "stand--in";

pub const APP: u64 = 1001;
pub const INSTALLATION: u64 = 111;

/// Who a push is by that carries the landing identity.
pub const LANDING: &str = "landing";

/// Who a push is by that carries the reading identity: what the daemon's
/// git has. The ruleset of the main line lets it do nothing there.
pub const READING: &str = "reading";

const HOST: &str = "github.com";

/// How long a silent client is waited for.
const SILENCE: Duration = Duration::from_secs(60);

/// A token the stand-in minted.
#[derive(Debug, Clone)]
pub struct Issued {
    pub secret: String,
    /// The names of the repositories it works on.
    pub repositories: Vec<String>,
    /// When the forge stops taking it, in seconds.
    pub ends: i64,
    /// How often it was taken, and how often it was not.
    pub taken: u32,
    pub refused: u32,
}

/// One update of a branch that a push asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    /// `landing`, or `token-<n>`: the nth token minted, from 0.
    pub by: String,
    pub repository: String,
    pub branch: String,
    pub taken: bool,
}

#[derive(Debug, Default)]
struct State {
    issued: Vec<Issued>,
    /// The JWTs the App proved itself with.
    proofs: Vec<String>,
    dead: u32,
    /// Requests that were for something else than the stand-in plays.
    strays: Vec<String>,
}

struct Shared {
    dir: PathBuf,
    git: PathBuf,
    /// Whether reading needs a credential too.
    private: bool,
    public: Vec<u8>,
    landing: String,
    reading: String,
    tls: Arc<rustls::ServerConfig>,
    stop: AtomicBool,
    state: Mutex<State>,
}

pub struct Forge {
    port: u16,
    shared: Arc<Shared>,
    server: Option<JoinHandle<()>>,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_secs()).unwrap()
}

/// A text nobody can guess, of letters and digits.
fn random(length: usize) -> String {
    const SIGNS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut bytes = vec![0; length];
    let mut source = fs::File::open("/dev/urandom").unwrap();
    source.read_exact(&mut bytes).unwrap();
    let sign = |byte: u8| char::from(SIGNS[usize::from(byte) % SIGNS.len()]);
    bytes.into_iter().map(sign).collect()
}

const OPENSSL: &str = "/usr/bin/openssl";

const CERTIFICATES: &str = "[req]
distinguished_name = name
[name]
[ca]
basicConstraints = critical, CA:TRUE
keyUsage = critical, keyCertSign
subjectKeyIdentifier = hash
[leaf]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature, keyEncipherment
extendedKeyUsage = serverAuth
subjectAltName = DNS:github.com
";

fn openssl(dir: &Path, args: &str) {
    let out = Command::new(OPENSSL)
        .args(args.split(' '))
        .current_dir(dir)
        .env_clear()
        .env("HOME", dir)
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .output()
        .expect("openssl");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "openssl {args}: {said}");
}

fn private_file(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}

/// The reason not to use the stand-in on this machine, when there is one.
pub fn lacking(git: &Path) -> Option<String> {
    if !Path::new(OPENSSL).is_file() {
        return Some(format!("{OPENSSL} is not there to make a key with"));
    }
    let said = Command::new(git).arg("--exec-path").output();
    let dir = said.map(|said| String::from_utf8_lossy(&said.stdout).trim().to_owned());
    let serves = dir.is_ok_and(|dir| Path::new(&dir).join("git-http-backend").is_file());
    (!serves).then(|| format!("{} has no http-backend", git.display()))
}

impl Forge {
    /// Starts the stand-in on a free port. Everything it needs is made in
    /// `dir`. `private`: reading a repository needs a credential too.
    pub fn start(dir: &Path, git: &Path, private: bool) -> Self {
        fs::create_dir_all(dir.join("home")).unwrap();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(dir.join("c.cnf"), CERTIFICATES).unwrap();
        for args in [
            "genrsa -out app.pem 2048",
            "rsa -in app.pem -pubout -out app.pub",
            "req -x509 -newkey rsa:2048 -nodes -config c.cnf -extensions ca -days 2 -subj /CN=stand-in -keyout ca.key -out ca.pem",
            "req -newkey rsa:2048 -nodes -config c.cnf -subj /CN=github.com -keyout tls.key -out tls.csr",
            "x509 -req -in tls.csr -CA ca.pem -CAkey ca.key -set_serial 2 -days 2 -extfile c.cnf -extensions leaf -out tls.pem",
        ] {
            openssl(dir, args);
        }
        for key in ["app.pem", "ca.key", "tls.key"] {
            fs::set_permissions(dir.join(key), fs::Permissions::from_mode(0o600)).unwrap();
        }
        let chain = vec![CertificateDer::from_pem_file(dir.join("tls.pem")).unwrap()];
        let key = PrivateKeyDer::from_pem_file(dir.join("tls.key")).unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let tls = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .unwrap();

        let landing = random(40);
        private_file(
            &dir.join("landing"),
            &format!("https://{LANDING}:{landing}@{HOST}\n"),
        );
        let reading = random(40);
        private_file(
            &dir.join("reading"),
            &format!("https://{READING}:{reading}@{HOST}\n"),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared {
            dir: dir.to_owned(),
            git: git.to_owned(),
            private,
            public: fs::read(dir.join("app.pub")).unwrap(),
            landing,
            reading,
            tls: Arc::new(tls),
            stop: AtomicBool::new(false),
            state: Mutex::default(),
        });
        let served = Arc::clone(&shared);
        let server = thread::spawn(move || {
            let mut clients = Vec::new();
            for client in listener.incoming() {
                if served.stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(client) = client else { continue };
                let served = Arc::clone(&served);
                clients.push(thread::spawn(move || {
                    // A client that goes away in the middle is its own loss.
                    let _ = served.client(client);
                }));
            }
            drop(listener);
            for client in clients {
                let _ = client.join();
            }
        });
        Self {
            port,
            shared,
            server: Some(server),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state.lock().unwrap()
    }

    /// Where the API is asked: a port of this host.
    pub fn api(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// The address of a repository, as the real forge has it.
    pub fn address(&self, name: &str) -> String {
        format!("https://{HOST}/{OWNER}/{name}.git")
    }

    /// The repository as the configuration names it.
    pub fn repository(&self, name: &str) -> String {
        format!("{HOST}/{OWNER}/{name}")
    }

    /// The repository on the disk of the forge.
    pub fn on_disk(&self, name: &str) -> PathBuf {
        self.shared.repos().join(OWNER).join(format!("{name}.git"))
    }

    /// Makes an empty repository with the ruleset on its main line. The
    /// App is installed for it. Whoever pushes to it by its path is the
    /// test itself and bound by nothing.
    pub fn make(&self, name: &str) -> PathBuf {
        let path = self.on_disk(name);
        fs::create_dir_all(&path).unwrap();
        let mut init = self.shared.git();
        init.args(["init", "-q", "--bare", "-b", "main"]).arg(&path);
        assert!(init.status().unwrap().success());
        // GUESS: the words. That a rule which restricts updates refuses
        // everybody who is not on its bypass list is documented.
        let hook = format!(
            "#!/bin/sh\n[ -n \"$REMOTE_USER\" ] || exit 0\nverdict=taken\n\
             if [ \"$1\" = refs/heads/main ] && [ \"$REMOTE_USER\" != {LANDING} ]; then verdict=refused; fi\n\
             printf '%s %s %s %s\\n' \"$REMOTE_USER\" \"$STANDIN_REPOSITORY\" \"$1\" $verdict >>'{}'\n\
             [ $verdict = taken ] && exit 0\n\
             echo \"error: GH013: Repository rule violations found for $1.\" >&2\n\
             echo '- Cannot update this protected ref.' >&2\nexit 1\n",
            self.shared.updates().display()
        );
        let file = path.join("hooks/update");
        fs::create_dir_all(path.join("hooks")).unwrap();
        fs::write(&file, hook).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// What `git` is configured with to find the stand-in in the place of
    /// the forge: words for `git -c`.
    pub fn git_config(&self) -> [String; 2] {
        [
            format!("http.proxy={}", self.api()),
            format!(
                "http.sslCAInfo={}",
                self.shared.dir.join("ca.pem").display()
            ),
        ]
    }

    /// Lines of a shell script that send every program after them to the
    /// stand-in, whichever `git` it finds: a program that is not told of
    /// the stand-in must fail here and never reach the real forge.
    pub fn every_way_out(&self) -> String {
        let names = ["https_proxy", "HTTPS_PROXY", "http_proxy", "ALL_PROXY"];
        let mut lines = String::from("unset no_proxy NO_PROXY\n");
        for name in names {
            lines.push_str(&format!("export {name}='{}'\n", self.api()));
        }
        let trusted = self.shared.dir.join("ca.pem");
        lines.push_str(&format!("export GIT_SSL_CAINFO='{}'\n", trusted.display()));
        lines
    }

    /// The file of git's own credential store with the landing identity.
    pub fn landing_file(&self) -> PathBuf {
        self.shared.dir.join("landing")
    }

    /// The same with the reading identity.
    pub fn reading_file(&self) -> PathBuf {
        self.shared.dir.join("reading")
    }

    /// The table of a Project for the mint's configuration.
    pub fn mint_table(&self, project: &str, repository: &str) -> String {
        format!(
            "[projects.{project}]\nrepository = \"{}\"\napp = {APP}\ninstallation = {INSTALLATION}\nkey = \"{}\"\n",
            self.repository(repository),
            self.shared.dir.join("app.pem").display()
        )
    }

    /// The next token is dead before its time: the forge says when it ends
    /// as always, and does not take it.
    pub fn next_token_is_dead(&self) {
        self.state().dead += 1;
    }

    pub fn issued(&self) -> Vec<Issued> {
        self.state().issued.clone()
    }

    pub fn strays(&self) -> Vec<String> {
        self.state().strays.clone()
    }

    /// Every branch a push over https wanted to move, in order.
    pub fn updates(&self) -> Vec<Update> {
        let text = fs::read_to_string(self.shared.updates()).unwrap_or_default();
        let line = |line: &str| {
            let words: Vec<&str> = line.split(' ').collect();
            let [by, repository, branch, verdict] = words[..] else {
                panic!("no line of the forge: {line:?}");
            };
            Update {
                by: by.to_owned(),
                repository: repository.to_owned(),
                branch: branch.trim_start_matches("refs/heads/").to_owned(),
                taken: verdict == "taken",
            }
        };
        text.lines().map(line).collect()
    }

    /// Everything secret there is: what it is, and its text. The tokens,
    /// the JWTs, the two identities and the lines of the App's key.
    pub fn secrets(&self) -> Vec<(&'static str, String)> {
        let state = self.state();
        let mut secrets = vec![
            ("the landing identity", self.shared.landing.clone()),
            ("the reading identity", self.shared.reading.clone()),
        ];
        for token in &state.issued {
            secrets.push(("a token of the forge", token.secret.clone()));
        }
        for proof in &state.proofs {
            secrets.push(("a JWT of the App", proof.clone()));
        }
        let key = fs::read_to_string(self.shared.dir.join("app.pem")).unwrap();
        let lines = key.lines().filter(|line| line.len() > 40);
        secrets.extend(lines.map(|line| ("the key of the App", line.to_owned())));
        secrets
    }

    /// Stops it and checks that nobody listens on its port any more.
    pub fn stop(&mut self) {
        let Some(server) = self.server.take() else {
            return;
        };
        self.shared.stop.store(true, Ordering::SeqCst);
        // Wakes the thread that waits for the next client.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        let _ = server.join();
    }

    /// Whether its port is free again. It is asked for a while: the system
    /// may give the number to another program for a moment, as the port a
    /// call of its own comes from.
    pub fn is_gone(&self) -> bool {
        if self.server.is_some() {
            return false;
        }
        let begun = Instant::now();
        while TcpListener::bind(("127.0.0.1", self.port)).is_err() {
            if begun.elapsed() > Duration::from_secs(5) {
                return false;
            }
            thread::sleep(Duration::from_millis(20));
        }
        true
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Forge {
    fn drop(&mut self) {
        self.stop();
    }
}

/// One request: its method, its path with the query, its headers in
/// lowercase, its body.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        let found = self.headers.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    }
}

fn line(from: &mut impl Read) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    let mut byte = [0];
    while !bytes.ends_with(b"\r\n") {
        from.read_exact(&mut byte)?;
        bytes.push(byte[0]);
    }
    bytes.truncate(bytes.len() - 2);
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn request<S: Read + Write>(stream: &mut S) -> std::io::Result<Request> {
    let first = line(stream)?;
    let mut words = first.split(' ').map(str::to_owned);
    let (method, path) = (words.next(), words.next());
    let mut headers = Vec::new();
    loop {
        let line = line(stream)?;
        let Some((key, value)) = line.split_once(':') else {
            break;
        };
        headers.push((key.to_ascii_lowercase(), value.trim().to_owned()));
    }
    let mut request = Request {
        method: method.unwrap_or_default(),
        path: path.unwrap_or_default(),
        headers,
        body: Vec::new(),
    };
    if request.header("expect").is_some() {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    if request.header("transfer-encoding") == Some("chunked") {
        loop {
            let size = line(stream)?;
            let size = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
            let mut chunk = vec![0; size];
            stream.read_exact(&mut chunk)?;
            line(stream)?;
            if size == 0 {
                break;
            }
            request.body.extend(chunk);
        }
    } else if let Some(size) = request.header("content-length") {
        request.body = vec![0; size.parse().unwrap_or(0)];
        stream.read_exact(&mut request.body)?;
    }
    Ok(request)
}

struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn say(status: u16, kind: &str, body: impl Into<Vec<u8>>) -> Response {
    Response {
        status,
        headers: vec![("Content-Type".to_owned(), kind.to_owned())],
        body: body.into(),
    }
}

impl Response {
    fn send(&self, stream: &mut impl Write) -> std::io::Result<()> {
        let mut head = format!("HTTP/1.1 {} Stand-in\r\n", self.status);
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.body.len()
        ));
        stream.write_all(head.as_bytes())?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

/// The user and the secret of an `Authorization: Basic` header.
fn basic(header: &str) -> Option<(String, String)> {
    const SIGNS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let text = header.strip_prefix("Basic ")?;
    let (mut bytes, mut held, mut bits) = (Vec::new(), 0u32, 0);
    for sign in text.bytes().take_while(|sign| *sign != b'=') {
        let value = SIGNS.iter().position(|known| *known == sign)?;
        held = (held << 6) | u32::try_from(value).ok()?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((held >> bits) & 0xff).ok()?);
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    let (user, secret) = text.split_once(':')?;
    Some((user.to_owned(), secret.to_owned()))
}

impl Shared {
    fn repos(&self) -> PathBuf {
        self.dir.join("repos")
    }

    fn updates(&self) -> PathBuf {
        self.dir.join("updates.log")
    }

    /// A `git` of the forge's own, which sees nothing of the host.
    fn git(&self) -> Command {
        let mut git = Command::new(&self.git);
        git.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.join("home"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        git
    }

    fn client(&self, mut stream: TcpStream) -> std::io::Result<()> {
        stream.set_read_timeout(Some(SILENCE))?;
        let asked = request(&mut stream)?;
        if asked.method != "CONNECT" {
            return self.mint(&asked).send(&mut stream);
        }
        if asked.path != format!("{HOST}:443") {
            self.state.lock().unwrap().strays.push(asked.path);
            return say(403, "text/plain", "not here\n").send(&mut stream);
        }
        stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
        let session = rustls::ServerConnection::new(Arc::clone(&self.tls));
        let session = session.map_err(std::io::Error::other)?;
        let mut stream = rustls::StreamOwned::new(session, stream);
        let asked = request(&mut stream)?;
        self.repository(&asked).send(&mut stream)?;
        stream.conn.send_close_notify();
        stream.flush()
    }

    /// `POST /app/installations/<id>/access_tokens`.
    fn mint(&self, asked: &Request) -> Response {
        let refuse = |status: u16, why: &str| {
            say(
                status,
                "application/json",
                json!({"message": why}).to_string(),
            )
        };
        let wanted = format!("/app/installations/{INSTALLATION}/access_tokens");
        let mut state = self.state.lock().unwrap();
        if asked.method != "POST" || asked.path != wanted {
            state
                .strays
                .push(format!("{} {}", asked.method, asked.path));
            return refuse(404, "Not Found");
        }
        let version = asked.header("x-github-api-version");
        if !matches!(version, None | Some("2022-11-28" | "2026-03-10")) {
            return refuse(410, "Gone");
        }
        // The JWT is the App's: signed with its key by RS256, made by now,
        // not at its end, and of no more than ten minutes from now.
        let bearer = asked.header("authorization");
        let Some(bearer) = bearer.and_then(|text| text.strip_prefix("Bearer ")) else {
            return refuse(401, "Requires authentication");
        };
        state.proofs.push(bearer.to_owned());
        let key = DecodingKey::from_rsa_pem(&self.public).unwrap();
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_exp = false;
        let Ok(proof) = decode::<Value>(bearer, &key, &validation) else {
            return refuse(401, "A JSON web token could not be decoded");
        };
        let claim = |name: &str| proof.claims[name].as_i64().unwrap_or(i64::MAX);
        let (made, ends, now) = (claim("iat"), claim("exp"), now());
        let app = APP.to_string();
        if proof.claims["iss"] != app.as_str() || made > now || ends <= now || ends > now + 600 {
            return refuse(401, "the claims are not those of the App");
        }

        let body: Value = serde_json::from_slice(&asked.body).unwrap_or(Value::Null);
        let installed: Vec<String> = fs::read_dir(self.repos().join(OWNER))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".git").map(str::to_owned)
            })
            .collect();
        // Without names the token is for every repository of the
        // installation, without permissions it has all of the App.
        let names = body["repositories"].as_array().map(|names| {
            let names = names.iter().filter_map(Value::as_str);
            names.map(str::to_owned).collect::<Vec<_>>()
        });
        let selected = names.is_some();
        let names = names.unwrap_or_else(|| installed.clone());
        let granted = json!({"contents": "write", "metadata": "read"});
        let mut may = body["permissions"].clone();
        if may.is_null() {
            may = granted.clone();
        }
        let more =
            |(what, level): (&String, &Value)| granted[what] != "write" && granted[what] != *level;
        let too_much = may.as_object().is_none_or(|may| may.iter().any(more));
        if names.iter().any(|name| !installed.contains(name)) || too_much {
            return refuse(422, "Validation failed");
        }
        // GUESS: that reading what a repository is comes with every token
        // and is named in the answer.
        may["metadata"] = json!("read");

        // The format the forge has rolled out since 2026-04-27.
        let part = |length| random(length);
        let secret = format!(
            "ghs_{APP}_{}.{}-_{}.{}",
            part(36),
            part(200),
            part(20),
            part(240)
        );
        let dead = state.dead > 0;
        state.dead = state.dead.saturating_sub(1);
        state.issued.push(Issued {
            secret: secret.clone(),
            repositories: names.clone(),
            ends: if dead { now - 1 } else { now + 3600 },
            taken: 0,
            refused: 0,
        });
        let ends = time::OffsetDateTime::from_unix_timestamp(now + 3600).unwrap();
        let mut answer = json!({
            "token": secret,
            "expires_at": ends.format(&time::format_description::well_known::Rfc3339).unwrap(),
            "permissions": may,
            "repository_selection": if selected { "selected" } else { "all" },
        });
        if selected {
            let listed = names.iter().enumerate().map(|(id, name)| {
                json!({
                    "id": id + 1,
                    "node_id": format!("R_{id}"),
                    "name": name,
                    "full_name": format!("{OWNER}/{name}"),
                    "private": self.private,
                    "owner": {"login": OWNER, "id": 1, "type": "User"},
                    "permissions": {"admin": false, "push": true, "pull": true},
                })
            });
            answer["repositories"] = listed.collect();
        }
        say(201, "application/json; charset=utf-8", answer.to_string())
    }

    /// Who asks, by the credential of a request; or the answer that
    /// refuses it. `None`: nobody, who may read what is public.
    fn who(
        &self,
        asked: &Request,
        name: &str,
        writes: bool,
    ) -> Result<Option<String>, Box<Response>> {
        // GUESS: the words of every refusal, and which of 403 and 404 a
        // token gets that is for another repository.
        let unknown = |why: &str| {
            let mut answer = say(401, "text/plain", format!("{why}\n"));
            let basic = "Basic realm=\"GitHub\"".to_owned();
            answer.headers.push(("WWW-Authenticate".to_owned(), basic));
            Err(Box::new(answer))
        };
        let Some(header) = asked.header("authorization") else {
            if writes || self.private {
                return unknown("No anonymous access.");
            }
            return Ok(None);
        };
        let Some((user, secret)) = basic(header) else {
            return unknown("Invalid credentials.");
        };
        if user == LANDING && secret == self.landing {
            return Ok(Some(LANDING.to_owned()));
        }
        if user == READING && secret == self.reading {
            return Ok(Some(READING.to_owned()));
        }
        let mut state = self.state.lock().unwrap();
        let mut known = state.issued.iter_mut().enumerate();
        let known = known.find(|(_, token)| token.secret == secret && user == "x-access-token");
        let Some((number, token)) = known else {
            return unknown("Invalid username or token.");
        };
        if token.ends <= now() {
            token.refused += 1;
            return unknown("Invalid username or token.");
        }
        if !token.repositories.iter().any(|own| own == name) {
            token.refused += 1;
            let (status, why) = if self.private {
                (404, "Repository not found.\n".to_owned())
            } else {
                (403, format!("Permission to {OWNER}/{name}.git denied.\n"))
            };
            return Err(Box::new(say(status, "text/plain", why)));
        }
        token.taken += 1;
        Ok(Some(format!("token-{number}")))
    }

    /// A repository over git's smart protocol, by git's own server program.
    fn repository(&self, asked: &Request) -> Response {
        let (path, query) = asked.path.split_once('?').unwrap_or((&asked.path, ""));
        let parts: Vec<&str> = path.trim_start_matches('/').splitn(3, '/').collect();
        let [owner, name, rest] = parts[..] else {
            return say(404, "text/plain", "Not Found\n");
        };
        let name = name.strip_suffix(".git").unwrap_or(name);
        let there = self.repos().join(OWNER).join(format!("{name}.git"));
        let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        let served = ["info/refs", "git-upload-pack", "git-receive-pack"].contains(&rest);
        if owner != OWNER || !name.bytes().all(plain) || !served || !there.is_dir() {
            return say(404, "text/plain", "Repository not found.\n");
        }
        let writes = rest == "git-receive-pack" || query == "service=git-receive-pack";
        let who = match self.who(asked, name, writes) {
            Ok(who) => who,
            Err(refused) => return *refused,
        };

        let mut backend = self.git();
        backend
            .arg("http-backend")
            .env("GIT_PROJECT_ROOT", self.repos())
            .env("GIT_HTTP_EXPORT_ALL", "1")
            .env("PATH_INFO", format!("/{OWNER}/{name}.git/{rest}"))
            .env("QUERY_STRING", query)
            .env("REQUEST_METHOD", &asked.method)
            .env("CONTENT_LENGTH", asked.body.len().to_string())
            .env("STANDIN_REPOSITORY", name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (header, variable) in [
            ("content-type", "CONTENT_TYPE"),
            ("content-encoding", "HTTP_CONTENT_ENCODING"),
            ("git-protocol", "HTTP_GIT_PROTOCOL"),
        ] {
            if let Some(value) = asked.header(header) {
                backend.env(variable, value);
            }
        }
        if let Some(who) = who {
            backend.env("REMOTE_USER", who);
        }
        let mut backend = backend.spawn().expect("git http-backend");
        let mut input = backend.stdin.take().unwrap();
        let body = asked.body.clone();
        let feed = thread::spawn(move || {
            let _ = input.write_all(&body);
        });
        let out = backend.wait_with_output().unwrap().stdout;
        let _ = feed.join();
        let Some(end) = out.windows(4).position(|at| at == b"\r\n\r\n") else {
            return say(500, "text/plain", "the server program said nothing\n");
        };
        let mut answer = Response {
            status: 200,
            headers: Vec::new(),
            body: out[end + 4..].to_vec(),
        };
        for line in String::from_utf8_lossy(&out[..end]).lines() {
            match line.split_once(": ") {
                Some(("Status", status)) => {
                    let code = status.split(' ').next().unwrap_or_default();
                    answer.status = code.parse().unwrap_or(500);
                }
                Some((key, value)) => answer.headers.push((key.to_owned(), value.to_owned())),
                None => {}
            }
        }
        answer
    }
}
