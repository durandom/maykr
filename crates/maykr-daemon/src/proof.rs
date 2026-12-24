//! The proof that the Slayer is the Slayer: a signature of the daemon's
//! challenge with their own SSH key.
//!
//! ```text
//! <config>/slayer/allowed_signers
//!     slayer sk-ssh-ed25519@openssh.com AAAA...      one line per key
//! ```
//!
//! The Slayer's client signs the challenge as OpenSSH signs a file
//! (`ssh-keygen -Y sign -n maykr-login`), with a key that asks for a touch
//! where the Slayer has one. The daemon checks the signature with the same
//! tool against the keys the configuration tree allows, under the name
//! `slayer` and for this one purpose: a signature the same key made for a
//! commit or a file is no proof.
//!
//! This is the check alone. It knows nothing of sessions and issues
//! nothing; the challenge is good once, and that is the token store's.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use maykr_api::{ProofError, SlayerProof};

/// The file of the allowed signers, below the configuration tree.
pub const ALLOWED_SIGNERS: &str = "slayer/allowed_signers";

/// The tool that checks a signature, where a system has it.
pub const DEFAULT_PROGRAM: &str = "/usr/bin/ssh-keygen";

/// The name the Slayer's keys stand under in the allowed signers.
pub const DEFAULT_IDENTITY: &str = "slayer";

/// What a signature must have been made for.
pub const DEFAULT_NAMESPACE: &str = "maykr-login";

/// How long the check may take.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// No signature is longer than this; a longer text is none.
const MAX_PROOF: usize = 64 * 1024;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// See the head of this file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshProof {
    program: PathBuf,
    allowed: PathBuf,
    identity: String,
    namespace: String,
    /// Where a signature lies while it is checked: the tool reads it from
    /// a file.
    scratch: PathBuf,
}

fn unavailable(reason: String) -> ProofError {
    ProofError::Unavailable { reason }
}

impl SshProof {
    /// A check against the allowed signers in this file. `scratch` is a
    /// directory of the daemon's own, in its state tree.
    pub fn new(allowed: impl Into<PathBuf>, scratch: impl Into<PathBuf>) -> Self {
        Self {
            program: PathBuf::from(DEFAULT_PROGRAM),
            allowed: allowed.into(),
            identity: DEFAULT_IDENTITY.to_owned(),
            namespace: DEFAULT_NAMESPACE.to_owned(),
            scratch: scratch.into(),
        }
    }

    /// The same check, with the tool at another place.
    #[must_use]
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.program = program.into();
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    pub fn allowed(&self) -> &Path {
        &self.allowed
    }

    /// Writes the signature where the tool reads it, for the daemon alone.
    fn keep(&self, proof: &str) -> io::Result<PathBuf> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.scratch)?;
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let path = self.scratch.join(format!("{}-{n}.sig", std::process::id()));
        let _ = fs::remove_file(&path);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(proof.as_bytes())?;
        Ok(path)
    }

    /// Runs the tool over the challenge and the kept signature. `true`:
    /// it found the signature good.
    fn check(&self, challenge: &str, signature: &Path) -> io::Result<bool> {
        let mut child = Command::new(&self.program)
            .args(["-Y", "verify", "-I", &self.identity, "-n", &self.namespace])
            .arg("-f")
            .arg(&self.allowed)
            .arg("-s")
            .arg(signature)
            .env_clear()
            .env("HOME", &self.scratch)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            // A tool that has made up its mind may close its end first.
            let _ = stdin.write_all(challenge.as_bytes());
        }
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status.success());
            }
            if started.elapsed() > PATIENCE {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the check did not come back",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl SlayerProof for SshProof {
    fn verify(&self, challenge: &str, proof: &str) -> Result<bool, ProofError> {
        // No error here repeats the proof or the challenge.
        if !self.allowed.is_file() {
            return Err(unavailable(format!(
                "{} is not there: write the Slayer's public key into it, one line \
                 `{} <key type> <key>`",
                self.allowed.display(),
                self.identity
            )));
        }
        // What cannot be a signature is not handed to the tool.
        let armored = proof
            .trim_start()
            .starts_with("-----BEGIN SSH SIGNATURE-----");
        if !armored || proof.len() > MAX_PROOF || challenge.is_empty() {
            return Ok(false);
        }
        let failed = |what: &str, error: io::Error| {
            unavailable(format!("{what} {}: {error}", self.program.display()))
        };
        let kept = self.keep(proof).map_err(|error| {
            unavailable(format!(
                "nothing can be written below {}: {error}",
                self.scratch.display()
            ))
        })?;
        let checked = self.check(challenge, &kept);
        let _ = fs::remove_file(&kept);
        checked.map_err(|error| failed("the signature could not be checked with", error))
    }
}
