//! A tool that comes as an archive per platform, with a file of checksums
//! beside it on its release host.

use maykr_core::{Call, CheckReport, Installed, Tool, ToolError, ToolVersion, Wanted};

use super::{Platform, Recipe, Site, failed, is_sha256};

/// One file on a release host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    /// Where it is fetched from.
    pub url: String,
    /// Its name, as the file of checksums lists it.
    pub file: String,
}

/// Where the archives of a tool come from.
pub trait ArchiveSource: Recipe {
    /// The version this adapter would have installed: the one it was
    /// written for.
    fn offered(&self) -> ToolVersion;

    /// The archive of a version for a platform.
    fn archive(&self, version: &ToolVersion, platform: Platform) -> Result<Download, String>;

    /// Where the file of checksums of a version lies.
    fn checksums(&self, version: &ToolVersion) -> String;
}

/// How long a download may take, in seconds.
const MAX_TIME: &str = "900";

/// Only the member that is the tool is taken out of the archive: whatever
/// else it holds, under whatever path, is not written.
const UNPACK: &str = r#"set -eu
mkdir -p "$2"
tar -xzf "$1" -C "$2" "$3"
chmod 0755 "$2/$3""#;

const CAT: &str = r#"cat "$1""#;

/// The command that fetches one file. Only `https` is fetched from a
/// release host, and a redirect may not leave it. A `file:` address is a
/// mirror on the host's own disk: what the tests use, and what a host
/// without a way out would use.
pub fn fetch_call(url: &str, to: &str) -> Result<Call, String> {
    let protocol = protocol_of(url)?;
    Ok(Call::new(
        "curl",
        &[
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            protocol,
            "--proto-redir",
            protocol,
            "--max-time",
            MAX_TIME,
            "--output",
            to,
            "--",
            url,
        ],
    ))
}

fn protocol_of(url: &str) -> Result<&'static str, String> {
    match url.split_once("://") {
        Some(("https", _)) => Ok("=https"),
        Some(("file", path)) if path.starts_with('/') => Ok("=file"),
        _ => Err(format!(
            "{url:?} is not fetched: a download comes over https, or from a file: mirror on the host"
        )),
    }
}

/// How long one part of a download may take, in seconds: within the limit
/// of one command, with time to say what came of it.
const PART_TIME: u64 = 30;

const _: () = assert!(PART_TIME + 5 <= maykr_api::ONE_CALL.as_secs());

/// How many parts a download may have. No Project has a beat while a tool
/// is changed, so this is what a slow release host can cost them.
const PARTS: u32 = 20;

/// The exit code that says: more came, and there is more to come. None of
/// `curl`'s own.
const MORE: i32 = 120;

/// Goes on with a download where it was. One that ran out of time and got
/// further may go on; one that got no further has failed.
const FETCH_PART: &str = r#"set -u
size() { if [ -f "$1" ]; then echo $(($(wc -c < "$1"))); else echo 0; fi; }
had=$(size "$1")
curl --fail --silent --show-error --location --proto "$3" --proto-redir "$3" \
    --continue-at - --max-time "$4" --output "$1" -- "$2"
code=$?
if [ "$code" -eq 28 ]; then
    if [ "$(size "$1")" -gt "$had" ]; then exit 120; fi
    echo "nothing more came in $4 seconds" >&2
fi
exit "$code""#;

/// A download in parts, each a command of its own, for a daemon others
/// wait for.
#[derive(Debug)]
pub(super) struct Fetch {
    url: String,
    protocol: &'static str,
    to: String,
    parts: u32,
}

impl Fetch {
    pub(super) fn new(url: String, to: String) -> Result<Self, String> {
        Ok(Self {
            protocol: protocol_of(&url)?,
            url,
            to,
            parts: 0,
        })
    }

    /// Fetches one part and says whether it was the last.
    pub(super) fn go_on(&mut self, site: &Site) -> Result<bool, ToolError> {
        let what = format!("fetching {}", self.url);
        if self.parts == PARTS {
            return Err(failed(format!(
                "{what} takes longer than {} minutes: it is given up on",
                u64::from(PARTS) * PART_TIME / 60
            )));
        }
        self.parts += 1;
        let time = PART_TIME.to_string();
        let words = [self.to.as_str(), &self.url, self.protocol, &time];
        let ran = site.run(&Call::sh(FETCH_PART, &words))?;
        if ran.code == Some(MORE) {
            return Ok(false);
        }
        Site::ended_well(&what, ran).map(|_| true)
    }
}

/// The sha256 a file of checksums names for a file: the line `<64 hex
/// digits>  <name>`, the name exactly. A name that stands there twice
/// with two sums is refused, as is a name that is not there.
pub fn expected_sum(checksums: &str, file: &str) -> Result<String, String> {
    let mut found: Option<String> = None;
    for line in checksums.lines() {
        let mut words = line.split_whitespace();
        let (Some(sum), Some(name), None) = (words.next(), words.next(), words.next()) else {
            continue;
        };
        // `sha256sum` marks a file read as binary with a star.
        if name.strip_prefix('*').unwrap_or(name) != file {
            continue;
        }
        if !is_sha256(sum) {
            return Err(format!(
                "the checksum listed for {file} is {sum:?}, which is no sha256"
            ));
        }
        let sum = sum.to_ascii_lowercase();
        match &found {
            Some(earlier) if *earlier != sum => {
                return Err(format!("{file} is listed twice, with two checksums"));
            }
            _ => found = Some(sum),
        }
    }
    found.ok_or_else(|| format!("no checksum is listed for {file}"))
}

/// A tool that is fetched as an archive and unpacked into the directory
/// of its version.
#[derive(Debug)]
pub struct ArchiveTool<S> {
    site: Site,
    source: S,
}

impl<S: ArchiveSource> ArchiveTool<S> {
    pub fn new(site: Site, source: S) -> Self {
        Self { site, source }
    }

    pub fn site(&self) -> &Site {
        &self.site
    }

    /// Fetches, compares and unpacks into the staging directory. Gives
    /// the directory that is to become the version's.
    fn stage(&self, version: &ToolVersion, staging: &str) -> Result<String, ToolError> {
        let platform = self.site.platform()?;
        let archive = self.source.archive(version, platform).map_err(failed)?;
        let held = format!("{staging}/{}", archive.file);
        let sums = format!("{staging}/checksums");
        for (url, to) in [
            (&archive.url, &held),
            (&self.source.checksums(version), &sums),
        ] {
            let call = fetch_call(url, to).map_err(failed)?;
            self.site.must(&format!("fetching {url}"), &call)?;
        }
        let listed = self
            .site
            .must("reading the checksums", &Call::sh(CAT, &[&sums]))?;
        let expected = expected_sum(&listed, &archive.file).map_err(failed)?;
        let found = self.site.sha256(&held)?;
        if found != expected {
            return Err(failed(format!(
                "the checksum of {} is {found}, and {expected} is the one published: nothing of it was unpacked",
                archive.file
            )));
        }
        let out = format!("{staging}/out");
        let unpack = Call::sh(UNPACK, &[held.as_str(), out.as_str(), self.source.binary()]);
        self.site.must("unpacking the archive", &unpack)?;
        // What a directory is called and what lies in it must not differ.
        let binary = format!("{out}/{}", self.source.binary());
        let says = self.site.says(&self.source, &binary)?;
        if says.as_deref() != Some(version.as_str()) {
            let says = says.unwrap_or_else(|| "nothing".to_owned());
            return Err(failed(format!(
                "the archive of version {version} holds a binary that says {says:?}"
            )));
        }
        Ok(out)
    }
}

impl<S: ArchiveSource> Tool for ArchiveTool<S> {
    fn installed(&self) -> Result<Option<ToolVersion>, ToolError> {
        self.site.in_use(&self.source)
    }

    fn available(&self) -> Result<Wanted, ToolError> {
        // Asked, so that a place that cannot be reached says so here too.
        self.site.active()?;
        Ok(Wanted::Version(self.source.offered()))
    }

    fn install(&mut self, wanted: &Wanted) -> Result<Installed, ToolError> {
        let Wanted::Version(version) = wanted else {
            return Err(failed(
                "this tool is installed by version: there is no \"the newest\"",
            ));
        };
        if self.site.has(version)? {
            return Ok(Installed::AlreadyThere(version.clone()));
        }
        let staging = self.site.stage(version.as_str())?;
        let staged = self.stage(version, &staging);
        let done = staged.and_then(|out| self.site.admit(&out, version));
        self.site.discard(&staging);
        done.map(|()| Installed::New(version.clone()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_comes_over_https_and_a_redirect_may_not_leave_it() {
        let call = fetch_call(
            "https://releases.example/v1/tool.tar.gz",
            "/t/s/tool.tar.gz",
        );
        let call = call.expect("https is fetched");
        assert_eq!(call.program, "curl");
        assert_eq!(
            call.args,
            [
                "--fail",
                "--silent",
                "--show-error",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-time",
                "900",
                "--output",
                "/t/s/tool.tar.gz",
                "--",
                "https://releases.example/v1/tool.tar.gz",
            ]
        );
    }

    #[test]
    fn a_mirror_on_the_hosts_disk_is_fetched_as_a_file_and_nothing_else_is() {
        let call = fetch_call("file:///srv/mirror/tool.tar.gz", "/t/x").expect("a mirror");
        assert!(call.args.windows(2).any(|w| w == ["--proto", "=file"]));
        assert!(
            call.args
                .windows(2)
                .any(|w| w == ["--proto-redir", "=file"])
        );

        for url in [
            "http://releases.example/tool.tar.gz",
            "ftp://releases.example/tool.tar.gz",
            "releases.example/tool.tar.gz",
            "file://relative/tool.tar.gz",
            "--output=/etc/passwd",
            "",
        ] {
            assert!(fetch_call(url, "/t/x").is_err(), "{url:?}");
        }
    }

    const SUMS: &str = "\
2608dcd53dbe03dd810a506359fd075a6097f4f81bc7c9c743a86d869e94538b  tool_1.4.2_android_arm64.tar.gz
14B7D8EDD3C45A1799F45BDFDFCF1A57DD85A83EC05432D9BCC8F4EB434D676B  tool_1.4.2_linux_amd64.tar.gz
984bb87255cba294343b22cc2e783531edf2e08842a1eb4b5568313dd80f3318 *tool_1.4.2_linux_arm64.tar.gz
";

    #[test]
    fn the_checksum_of_a_file_is_the_one_on_its_own_line() {
        assert_eq!(
            expected_sum(SUMS, "tool_1.4.2_linux_amd64.tar.gz").as_deref(),
            Ok("14b7d8edd3c45a1799f45bdfdfcf1a57dd85a83ec05432d9bcc8f4eb434d676b")
        );
        // Marked as binary by the tool that wrote the list.
        assert_eq!(
            expected_sum(SUMS, "tool_1.4.2_linux_arm64.tar.gz").as_deref(),
            Ok("984bb87255cba294343b22cc2e783531edf2e08842a1eb4b5568313dd80f3318")
        );
    }

    #[test]
    fn a_file_that_is_not_listed_or_listed_badly_has_no_checksum() {
        // Not there, and not there under a name that only ends alike.
        assert!(expected_sum(SUMS, "tool_1.4.2_darwin_arm64.tar.gz").is_err());
        assert!(expected_sum(SUMS, "linux_amd64.tar.gz").is_err());
        assert!(expected_sum("", "tool.tar.gz").is_err());
        // A sum that is none.
        assert!(expected_sum("abc123  tool.tar.gz\n", "tool.tar.gz").is_err());
        // Twice with two sums; twice with the same one is the same fact.
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let twice = format!("{a}  tool.tar.gz\n{b}  tool.tar.gz\n");
        assert!(expected_sum(&twice, "tool.tar.gz").is_err());
        let same = format!("{a}  tool.tar.gz\n{a}  tool.tar.gz\n");
        assert_eq!(expected_sum(&same, "tool.tar.gz"), Ok(a));
    }
}
