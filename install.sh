#!/bin/sh
# Installs the `mimic` command line from its GitHub releases, on macOS or Linux:
#
#   curl -fsSL https://github.com/JRileyH/mimic-cli/releases/latest/download/install.sh | sh
#
# Needs only curl (or wget) and the usual system tools. Settings, as environment variables:
#
#   MIMIC_VERSION=v0.2.0          a particular release (default: the latest)
#   MIMIC_INSTALL_DIR=/usr/local/bin  where `mimic` goes (default: ~/.local/bin)
#
#   curl -fsSL https://github.com/JRileyH/mimic-cli/releases/latest/download/install.sh | MIMIC_INSTALL_DIR=/usr/local/bin sh
set -eu

repo="JRileyH/mimic-cli"
version="${MIMIC_VERSION:-latest}"
dir="${MIMIC_INSTALL_DIR:-${HOME:?}/.local/bin}"

fail() {
	echo "mimic install: $*" >&2
	exit 1
}

case "$(uname -s)" in
Darwin) os=apple-darwin ;;
Linux) os=unknown-linux-musl ;; # static: runs on any Linux
*) fail "no build for $(uname -s) here; see https://github.com/$repo/releases" ;;
esac

case "$(uname -m)" in
x86_64 | amd64) arch=x86_64 ;;
arm64 | aarch64) arch=aarch64 ;;
*) fail "no build for $(uname -m) here; see https://github.com/$repo/releases" ;;
esac

# A shell under Rosetta says x86_64 on Apple silicon; the native build is the one to have.
if [ "$os" = apple-darwin ] && [ "$arch" = x86_64 ] &&
	[ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then
	arch=aarch64
fi

case "$version" in
latest) base="https://github.com/$repo/releases/latest/download" ;;
v*) base="https://github.com/$repo/releases/download/$version" ;;
*) base="https://github.com/$repo/releases/download/v$version" ;;
esac

if command -v curl >/dev/null 2>&1; then
	fetch() { curl -fsSL --retry 3 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
	fetch() { wget -q -O "$2" "$1"; }
else
	fail "needs curl or wget"
fi

asset="mimic-$arch-$os"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "Downloading $asset ($version)"
fetch "$base/$asset" "$tmp/mimic" || fail "couldn't download $base/$asset"
fetch "$base/$asset.sha256" "$tmp/mimic.sha256" || fail "couldn't download $base/$asset.sha256"

want="$(cut -d ' ' -f 1 <"$tmp/mimic.sha256")"
if command -v sha256sum >/dev/null 2>&1; then
	got="$(sha256sum "$tmp/mimic" | cut -d ' ' -f 1)"
elif command -v shasum >/dev/null 2>&1; then
	got="$(shasum -a 256 "$tmp/mimic" | cut -d ' ' -f 1)"
else
	got=""
	echo "No sha256sum or shasum, so the checksum isn't checked" >&2
fi
if [ -n "$got" ] && [ "$got" != "$want" ]; then
	fail "checksum doesn't match: expected $want, got $got"
fi

chmod +x "$tmp/mimic"
mkdir -p "$dir" || fail "couldn't make $dir; set MIMIC_INSTALL_DIR to a folder you can write"
mv -f "$tmp/mimic" "$dir/mimic" || fail "couldn't write $dir/mimic; set MIMIC_INSTALL_DIR to a folder you can write"

echo "Installed $("$dir/mimic" version 2>/dev/null || echo mimic) at $dir/mimic"

case ":$PATH:" in
*":$dir:"*) ;;
*)
	echo
	echo "$dir isn't on your PATH. Add it, in your shell's startup file:"
	echo "  export PATH=\"$dir:\$PATH\""
	;;
esac

echo
echo "Next: mimic auth"
