#!/bin/sh
# Builds what a Session on another Arena needs of vega itself, for the kind
# of host this runs on, and packs it: the CLI and the program of the shims.
# Prints the table for `tools.toml` on the daemon's host: `from` is the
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

CARGO_TARGET_DIR="$root/target"
VEGA2_VERSION="0.0.0+$(git rev-parse --short=12 HEAD)"
export CARGO_TARGET_DIR VEGA2_VERSION
cargo build --release --locked --bin vega --bin vega-shim

file="vega-$VEGA2_VERSION-$system.tar.gz"
tar -czf "$out/$file" -C "$CARGO_TARGET_DIR/release" vega vega-shim
if command -v sha256sum >/dev/null 2>&1; then
    sum=$(sha256sum "$out/$file")
else
    sum=$(shasum -a 256 "$out/$file")
fi

cat <<EOF
# $out/$file
[release.vega]
version = "$VEGA2_VERSION"
from = "$out"
[release.vega.files]
EOF
printf '%s = { file = "%s", sha256 = "%s" }\n' "$system" "$file" "${sum%% *}"
