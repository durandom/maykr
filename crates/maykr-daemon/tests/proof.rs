//! The proof of the Slayer as a signature with their own SSH key, checked
//! against the allowed signers of the daemon's configuration. The keys
//! of these tests are made when the tests run, in a throwaway directory.

mod scratch;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use maykr_api::{ProofError, SlayerProof};
use maykr_daemon::proof::{DEFAULT_IDENTITY, DEFAULT_NAMESPACE, DEFAULT_PROGRAM, SshProof};
use scratch::Scratch;

const CHALLENGE: &str = "maykr-challenge-5f0c7d1e";

fn keygen(home: &Path) -> Command {
    let mut command = Command::new(DEFAULT_PROGRAM);
    command.env_clear().env("HOME", home);
    command
}

/// Makes a key pair without a passphrase and gives the private key's file.
fn key(scratch: &Scratch, name: &str) -> PathBuf {
    let path = scratch.path().join(name);
    let made = keygen(scratch.path())
        .args(["-q", "-t", "ed25519", "-N", "", "-C", name, "-f"])
        .arg(&path)
        .status()
        .expect("the key tool runs");
    assert!(made.success());
    path
}

/// Signs as the Slayer's client does.
fn sign(scratch: &Scratch, key: &Path, namespace: &str, challenge: &str) -> String {
    let mut child = keygen(scratch.path())
        .args(["-Y", "sign", "-n", namespace, "-f"])
        .arg(key)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the key tool runs");
    let mut stdin = child.stdin.take().expect("stdin");
    stdin
        .write_all(challenge.as_bytes())
        .expect("the challenge");
    drop(stdin);
    let out = child.wait_with_output().expect("a signature");
    assert!(out.status.success());
    String::from_utf8(out.stdout).expect("an armored signature")
}

/// The allowed signers of a daemon whose Slayer has this key.
fn allow(scratch: &Scratch, key: &Path) -> PathBuf {
    let public = fs::read_to_string(key.with_extension("pub")).expect("the public key");
    let path = scratch.path().join("allowed_signers");
    fs::write(&path, format!("{DEFAULT_IDENTITY} {public}")).expect("the allowed signers");
    path
}

fn proof(scratch: &Scratch, allowed: &Path) -> SshProof {
    SshProof::new(allowed, scratch.path().join("proofs"))
}

#[test]
fn a_signature_of_the_challenge_by_the_slayers_key_is_a_proof() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let checker = proof(&scratch, &allow(&scratch, &key));
    let signed = sign(&scratch, &key, DEFAULT_NAMESPACE, CHALLENGE);
    assert_eq!(checker.verify(CHALLENGE, &signed), Ok(true));
    // Nothing of a proof is kept once it is checked.
    let left = fs::read_dir(scratch.path().join("proofs")).map_or(0, Iterator::count);
    assert_eq!(left, 0);
}

#[test]
fn a_signature_of_another_challenge_is_no_proof() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let checker = proof(&scratch, &allow(&scratch, &key));
    let signed = sign(&scratch, &key, DEFAULT_NAMESPACE, "maykr-challenge-other");
    assert_eq!(checker.verify(CHALLENGE, &signed), Ok(false));
}

#[test]
fn a_signature_by_a_key_that_is_not_allowed_is_no_proof() {
    let scratch = Scratch::new("proof");
    let slayer = key(&scratch, "slayer");
    let agent = key(&scratch, "agent");
    let checker = proof(&scratch, &allow(&scratch, &slayer));
    let signed = sign(&scratch, &agent, DEFAULT_NAMESPACE, CHALLENGE);
    assert_eq!(checker.verify(CHALLENGE, &signed), Ok(false));
}

#[test]
fn a_signature_made_for_another_purpose_is_no_proof() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let checker = proof(&scratch, &allow(&scratch, &key));
    // The same key signs commits and files: none of those logs anybody in.
    let signed = sign(&scratch, &key, "git", CHALLENGE);
    assert_eq!(checker.verify(CHALLENGE, &signed), Ok(false));
}

#[test]
fn a_text_that_is_no_signature_is_no_proof() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let checker = proof(&scratch, &allow(&scratch, &key));
    for text in ["", "let me in", "signed by the Slayer's key", CHALLENGE] {
        assert_eq!(checker.verify(CHALLENGE, text), Ok(false), "{text:?}");
    }
    let huge = "A".repeat(1 << 20);
    assert_eq!(checker.verify(CHALLENGE, &huge), Ok(false));
}

#[test]
fn without_the_allowed_signers_nothing_can_be_checked() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let signed = sign(&scratch, &key, DEFAULT_NAMESPACE, CHALLENGE);
    let missing = scratch.path().join("allowed_signers");
    let checker = proof(&scratch, &missing);
    // That is no "no": unknown stops, and says what to do.
    let Err(ProofError::Unavailable { reason }) = checker.verify(CHALLENGE, &signed) else {
        panic!("a proof was judged without the allowed signers");
    };
    assert!(reason.contains("allowed_signers"), "{reason}");
}

#[test]
fn without_the_key_tool_nothing_can_be_checked() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let signed = sign(&scratch, &key, DEFAULT_NAMESPACE, CHALLENGE);
    let checker =
        proof(&scratch, &allow(&scratch, &key)).with_program(scratch.path().join("no-such-tool"));
    assert!(matches!(
        checker.verify(CHALLENGE, &signed),
        Err(ProofError::Unavailable { .. })
    ));
}

#[test]
fn no_answer_repeats_the_proof() {
    let scratch = Scratch::new("proof");
    let key = key(&scratch, "slayer");
    let signed = sign(&scratch, &key, DEFAULT_NAMESPACE, CHALLENGE);
    let body = signed.lines().nth(1).expect("the body of the signature");
    let checker = proof(&scratch, &scratch.path().join("gone"));
    let error = checker.verify(CHALLENGE, &signed).unwrap_err();
    assert!(!error.to_string().contains(body));
}
