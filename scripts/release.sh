#!/bin/sh
# Builds what a Session on another Arena needs of maykr itself, for the kind
# of host this runs on, and packs it: the CLI, the program of the shims and
# the one of the status line. The daemon refuses an archive that lacks one of
# them. Prints the table for `tools.toml` on the daemon's host: `from` is the
# directory there that the archives are copied to. Installs nothing.
#
# usage: sh scripts/release.sh <directory for the archive>
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
out=${1:?usage: sh scripts/release.sh <directory for the archive>}
mkdir -p "$out"
out=$(CDPATH='' cd -- "$out" && pwd)
cd "$root"

if [ -n "$(git status --porcelain)" ]; then
    echo "the checkout has changes: a release is built from a commit" >&2
    exit 1
fi

case "$(uname -s)" in
    Linux) system=linux ;;
    Darwin) system=macos ;;
    *) echo "no release for $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
    x86_64 | amd64) system=$system-x64 ;;
    aarch64 | arm64) system=$system-arm64 ;;
    *) echo "no release for $(uname -m)" >&2; exit 1 ;;
esac

export CARGO_INCREMENTAL=0
CARGO_TARGET_DIR="$root/target"
MAYKR_VERSION="0.0.0+$(git rev-parse --short=12 HEAD)"
export CARGO_TARGET_DIR MAYKR_VERSION
cargo build --release --locked --bin maykr --bin maykr-shim --bin maykr-statusline

file="maykr-$MAYKR_VERSION-$system.tar.gz"
tar -czf "$out/$file" -C "$CARGO_TARGET_DIR/release" maykr maykr-shim maykr-statusline
if command -v sha256sum >/dev/null 2>&1; then
    sum=$(sha256sum "$out/$file")
else
    sum=$(shasum -a 256 "$out/$file")
fi

cat <<EOF
# $out/$file
[release.maykr]
version = "$MAYKR_VERSION"
from = "$out"
[release.maykr.files]
EOF
printf '%s = { file = "%s", sha256 = "%s" }\n' "$system" "$file" "${sum%% *}"
