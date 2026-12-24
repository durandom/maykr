//! A tool that is placed from a release the Slayer named: one archive per
//! platform, each with its checksum in the configuration of the daemon.
//!
//! It is how maykr's own programs come to a host of another kind. The
//! daemon cannot build them, so somebody builds an archive there, puts it
//! where the configuration says, and writes down its checksum. From then on
//! the daemon does the rest: compare, place, check, keep the one before,
//! switch.
//!
//! An archive in a directory of the daemon's host is read and compared
//! before a byte of it is sent; an archive on a release host is fetched on
//! the Arena and compared there before it is unpacked. Nothing is written
//! on the daemon's disk either way. What was sent is compared once more
//! where it arrived.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use maykr_core::{Call, CheckReport, Installed, Tool, ToolError, ToolVersion, Wanted};
use ring::digest::{SHA256, digest};

use super::archive::Fetch;
use super::{Platform, Recipe, Site, failed};
use crate::programs::PROGRAMS;

/// Where the archives of a release lie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A directory on the daemon's own host, which the Slayer fills.
    Directory(PathBuf),
    /// An address the Arena fetches from: `<address>/<file>`.
    Address(String),
}

/// The archive for one platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFile {
    /// Its name below the origin: a plain name.
    pub file: String,
    /// Its sha256, as 64 lowercase hex digits.
    pub sha256: String,
}

/// One version of a tool, as the Slayer named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: ToolVersion,
    pub from: Origin,
    pub files: Vec<(Platform, ReleaseFile)>,
}

impl Release {
    /// What is wrong with the archives that lie on the daemon's own host:
    /// one line each. Nothing is asked of a release host.
    pub fn troubles(&self) -> Vec<String> {
        let Origin::Directory(dir) = &self.from else {
            return Vec::new();
        };
        let looked = self.files.iter().map(|(_, file)| file.read(dir));
        looked.filter_map(Result::err).collect()
    }
}

impl ReleaseFile {
    /// Reads and compares an archive on the daemon's host.
    fn read(&self, dir: &Path) -> Result<Vec<u8>, String> {
        let path = dir.join(&self.file);
        let bytes = std::fs::read(&path)
            .map_err(|error| format!("{} cannot be read: {error}", path.display()))?;
        self.compared(&sha256_of(&bytes), "on the daemon's host")?;
        Ok(bytes)
    }

    fn compared(&self, found: &str, place: &str) -> Result<(), String> {
        if found == self.sha256 {
            return Ok(());
        }
        Err(format!(
            "the checksum of {} {place} is {found}, and the one named in {PROGRAMS} is {}: nothing of it is placed",
            self.file, self.sha256
        ))
    }
}

/// How much of an archive goes over in one command, which is one piece of
/// the install.
const PIECE: usize = 1 << 20;

/// Appends what comes in, as base64, to a file. Older systems know only
/// one of the two letters.
const APPEND: &str = r#"set -eu
if printf '' | base64 -d >/dev/null 2>&1; then base64 -d >> "$1"; else base64 -D >> "$1"; fi"#;

/// Takes the named programs out of an archive, each from the one member
/// that has its name, wherever in the archive that lies. The archive names
/// no path that is written.
const UNPACK: &str = r#"set -eu
archive=$1; out=$2; shift 2
mkdir -p "$out"
tar -tf "$archive" > "$archive.list"
for name in "$@"; do
    member=$(awk -F/ -v name="$name" '$NF == name' "$archive.list")
    case $member in
        '') echo "the archive holds no $name" >&2; exit 5;;
        *'
'*) echo "the archive holds more than one $name" >&2; exit 5;;
    esac
    tar -xOf "$archive" "$member" > "$out/$name"
    chmod 0755 "$out/$name"
done"#;

/// A tool that is placed from the release the configuration names.
#[derive(Debug)]
pub struct ReleaseTool<S> {
    site: Site,
    source: S,
    /// The name of the tool, as the configuration has it.
    name: String,
    release: Option<Release>,
    /// The install that is under way.
    placing: Option<Placing>,
}

/// An install between two of its pieces.
#[derive(Debug)]
struct Placing {
    wanted: Wanted,
    version: ToolVersion,
    file: ReleaseFile,
    staging: String,
    coming: Coming,
}

/// How the archive comes to the Arena, and how far it is.
#[derive(Debug)]
enum Coming {
    Sent {
        bytes: Vec<u8>,
        sent: usize,
    },
    Fetched(Fetch),
    /// It is there as a whole.
    There,
}

/// What the first piece of an install found.
enum Begun {
    Placing(Placing),
    Over(Installed),
}

/// The archive in a staging directory.
fn held_in(staging: &str) -> String {
    format!("{staging}/archive")
}

impl Placing {
    fn held(&self) -> String {
        held_in(&self.staging)
    }
}

fn sha256_of(bytes: &[u8]) -> String {
    let sum = digest(&SHA256, bytes);
    sum.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

impl<S: Recipe> ReleaseTool<S> {
    /// `release` is `None` when the configuration names none: the tool is
    /// then asked and checked, and `install` says what a person must do.
    pub fn new(site: Site, source: S, name: &str, release: Option<Release>) -> Self {
        Self {
            site,
            source,
            name: name.to_owned(),
            release,
            placing: None,
        }
    }

    pub fn site(&self) -> &Site {
        &self.site
    }

    /// Brings one part more of the archive to the Arena.
    fn bring(&self, placing: &mut Placing) -> Result<(), ToolError> {
        let held = placing.held();
        let whole = match &mut placing.coming {
            Coming::There => true,
            Coming::Fetched(fetch) => fetch.go_on(&self.site)?,
            Coming::Sent { bytes, sent } => {
                let end = bytes.len().min(*sent + PIECE);
                let call = Call::sh(APPEND, &[&held]).stdin(&STANDARD.encode(&bytes[*sent..end]));
                self.site.must("sending the archive", &call)?;
                *sent = end;
                end == bytes.len()
            }
        };
        if whole {
            placing.coming = Coming::There;
        }
        Ok(())
    }

    /// Compares the archive that is there, unpacks it and gives it its
    /// place.
    fn admit(&self, placing: &Placing) -> Result<(), ToolError> {
        let Placing { file, version, .. } = placing;
        let held = placing.held();
        file.compared(&self.site.sha256(&held)?, "on the arena")
            .map_err(failed)?;
        let out = format!("{}/out", placing.staging);
        let mut words = vec![held.as_str(), out.as_str()];
        words.extend(self.source.files());
        self.site
            .must("unpacking the archive", &Call::sh(UNPACK, &words))?;
        // What a directory is called and what lies in it must not differ.
        let binary = format!("{out}/{}", self.source.binary());
        let says = self.site.says(&self.source, &binary)?;
        if says.as_deref() != Some(version.as_str()) {
            let says = says.unwrap_or_else(|| "nothing".to_owned());
            return Err(failed(format!(
                "[release.{}] names version {version}, and the binary in {} says {says:?}: was it built for this host?",
                self.name, file.file
            )));
        }
        self.site.admit(&out, version)
    }

    /// Looks whether there is something to install and whether it is what
    /// was named, and makes a place for it.
    fn begin(&self, wanted: &Wanted) -> Result<Begun, ToolError> {
        if let Wanted::Version(version) = wanted
            && self.site.has(version)?
        {
            // A daemon that died behind the move left the archive.
            self.site.discard(&self.site.staging(version.as_str()));
            return Ok(Begun::Over(Installed::AlreadyThere(version.clone())));
        }
        let platform = self.site.platform()?;
        let Some(release) = &self.release else {
            return Ok(Begun::Over(Installed::NotPossible {
                human: self.human(),
            }));
        };
        let version = &release.version;
        if let Wanted::Version(asked) = wanted
            && asked != version
        {
            return Err(failed(format!(
                "version {asked} was asked for, and [release.{}] names {version}",
                self.name
            )));
        }
        let mut files = release.files.iter();
        let Some((_, file)) = files.find(|(known, _)| *known == platform) else {
            return Ok(Begun::Over(Installed::NotPossible {
                human: format!(
                    "the host is {platform}, and [release.{0}] names no archive for it: have {0} {version} built there, and add its file and checksum under [release.{0}.files]",
                    self.name
                ),
            }));
        };
        // The rule: a wrong checksum places nothing. So the archive is
        // compared before anything is made on the Arena.
        let staging = self.site.staging(version.as_str());
        let coming = match &release.from {
            Origin::Directory(dir) => Coming::Sent {
                bytes: file.read(dir).map_err(failed)?,
                sent: 0,
            },
            Origin::Address(address) => {
                let url = format!("{address}/{}", file.file);
                Coming::Fetched(Fetch::new(url, held_in(&staging)).map_err(failed)?)
            }
        };
        self.site.stage(version.as_str())?;
        Ok(Begun::Placing(Placing {
            wanted: wanted.clone(),
            version: version.clone(),
            file: file.clone(),
            staging,
            coming,
        }))
    }

    fn human(&self) -> String {
        format!(
            "name a release of {0} under [release.{0}] in the daemon's {1}: its version, where its archives lie, and the checksum of the one for each platform",
            self.name, PROGRAMS
        )
    }
}

impl<S: Recipe> Tool for ReleaseTool<S> {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.site.in_use(&self.source)
    }

    fn available(&self) -> Result<Wanted, ToolError> {
        // Asked, so that a place that cannot be reached says so here too.
        self.site.active()?;
        let named = self.release.as_ref();
        Ok(named.map_or(Wanted::Newest, |release| {
            Wanted::Version(release.version.clone())
        }))
    }

    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        self.placing = None;
        loop {
            if let Some(done) = self.install_piece(wanted)? {
                return Ok(done);
            }
        }
    }

    /// The first piece looks and makes ready, every one after it brings a
    /// part of the archive, and the last one places what is in it.
    fn install_piece(&mut self, wanted: &Wanted) -> Result<Option<Installed>, ToolError> {
        let under_way = self.placing.take().filter(|p| p.wanted == *wanted);
        let Some(mut placing) = under_way else {
            return Ok(match self.begin(wanted)? {
                Begun::Over(done) => Some(done),
                Begun::Placing(placing) => {
                    self.placing = Some(placing);
                    None
                }
            });
        };
        let there = matches!(placing.coming, Coming::There);
        let done = if there {
            self.admit(&placing)
        } else {
            self.bring(&mut placing)
        };
        if done.is_ok() && !there {
            self.placing = Some(placing);
            return Ok(None);
        }
        self.site.discard(&placing.staging);
        done.map(|()| Some(Installed::New(placing.version)))
    }

    fn check(&self, version: &ToolVersion) -> Result<CheckReport, ToolError> {
        self.site.check(&self.source, version)
    }

    fn activate(&mut self, version: &ToolVersion) -> Result<(), ToolError> {
        self.site.activate(version)
    }

    fn rollback(&mut self) -> Result<ToolVersion, ToolError> {
        self.site.rollback()
    }
}
