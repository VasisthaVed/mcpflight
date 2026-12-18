#!/usr/bin/env sh
# Install mcpflight from GitHub Releases (prebuilt binary, checksum-verified).
#
#   curl -fsSL https://raw.githubusercontent.com/VasisthaVed/mcpflight/main/scripts/install.sh | sh
#
# Environment:
#   MCPFLIGHT_VERSION      release version without the leading v (default: latest)
#   MCPFLIGHT_INSTALL_DIR  where the binary goes (default: ~/.local/bin)
set -eu

repo="VasisthaVed/mcpflight"
version="${MCPFLIGHT_VERSION:-latest}"
install_dir="${MCPFLIGHT_INSTALL_DIR:-$HOME/.local/bin}"

os=$(uname -s)
arch=$(uname -m)
case "$os-$arch" in
  Linux-x86_64)    target=x86_64-unknown-linux-gnu ;;
  Darwin-arm64)    target=aarch64-apple-darwin ;;
  MINGW*-x86_64|MSYS*-x86_64|CYGWIN*-x86_64) target=x86_64-pc-windows-msvc ;;
  *)
    echo "mcpflight: no prebuilt binary for $os-$arch - try: cargo install mcpflight" >&2
    exit 1
    ;;
esac

if [ "$version" = "latest" ]; then
  # Resolve the latest tag (the archive names embed the version).
  tag=$(curl -fsSL "https://api.github.com/repos/$repo/releases/latest" |
    sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' | head -n1)
  if [ -z "$tag" ]; then
    echo "mcpflight: could not resolve the latest release" >&2
    exit 1
  fi
  version="$tag"
fi

base="https://github.com/$repo/releases/download/v$version"
archive="mcpflight-v$version-$target.tar.gz"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

echo "mcpflight: downloading $archive"
curl -fsSL "$base/$archive" -o "$tmp/$archive"

# Checksum verification against the release's published checksums.
if curl -fsSL "$base/checksums-sha256.txt" -o "$tmp/checksums.txt"; then
  expected=$(grep " $archive\$" "$tmp/checksums.txt" | awk '{print $1}')
  if [ -n "$expected" ]; then
    if command -v sha256sum >/dev/null 2>&1; then
      actual=$(sha256sum "$tmp/$archive" | awk '{print $1}')
    else
      actual=$(shasum -a 256 "$tmp/$archive" | awk '{print $1}')
    fi
    if [ "$actual" != "$expected" ]; then
      echo "mcpflight: checksum mismatch - refusing to install" >&2
      exit 1
    fi
    echo "mcpflight: checksum ok"
  fi
fi

tar -xzf "$tmp/$archive" -C "$tmp"
mkdir -p "$install_dir"
bin="$tmp/mcpflight"
[ -f "$tmp/mcpflight.exe" ] && bin="$tmp/mcpflight.exe"
cp "$bin" "$install_dir/"
chmod +x "$install_dir/mcpflight" 2>/dev/null || true
echo "mcpflight: installed $("$install_dir/mcpflight" --version 2>/dev/null || echo "mcpflight") to $install_dir"
case ":$PATH:" in
  *":$install_dir:"*) ;;
  *) echo "mcpflight: add $install_dir to your PATH" ;;
esac
