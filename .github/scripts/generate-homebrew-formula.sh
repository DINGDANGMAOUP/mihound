#!/usr/bin/env bash
set -euo pipefail

repo=$1
tag=$2
formula=$3
dist=$4
if [[ ! $tag =~ ^cli-v[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "Expected a stable cli-vX.Y.Z tag, got $tag" >&2
  exit 1
fi
GITHUB_REPOSITORY="$repo" bash "$(dirname "$0")/check-release-tag.sh" cli "$tag" >/dev/null

version=${tag#cli-v}
base_url="https://github.com/$repo/releases/download/$tag"
current=
if [[ -f $formula ]]; then
  current=$(ruby -rrubygems -e '
    current = File.read(ARGV[0])[/^\s*version "([^"]+)"/, 1]
    abort "Cannot read current Formula version" unless current
    abort "Refusing downgrade from #{current} to #{ARGV[1]}" if Gem::Version.new(current) > Gem::Version.new(ARGV[1])
    puts current
  ' "$formula" "$version")
fi

checksum() {
  local name="mihound-$1.tar.gz" actual expected
  actual=$(cd "$dist" && shasum -a 256 "$name") || return 1
  expected=$(cat "$dist/$name.sha256") || return 1
  if [[ $actual != "$expected" ]]; then
    echo "Checksum mismatch for $name" >&2
    exit 1
  fi
  echo "${actual%% *}"
}

darwin_amd64=$(checksum darwin-amd64)
darwin_arm64=$(checksum darwin-arm64)
linux_amd64=$(checksum linux-amd64)
linux_arm64=$(checksum linux-arm64)

preview=$(mktemp)
trap 'rm -f "$preview"' EXIT
cat > "$preview" <<EOF
class Mihound < Formula
  desc "Manage and control mihomo proxy services"
  homepage "https://github.com/$repo"
  version "$version"
  license "MIT"

  livecheck do
    url :homepage
    regex(/^cli-v(\\d+\\.\\d+\\.\\d+)$/i)
    strategy :git
  end

  on_macos do
    on_arm do
      url "$base_url/mihound-darwin-arm64.tar.gz"
      sha256 "$darwin_arm64"
    end
    on_intel do
      url "$base_url/mihound-darwin-amd64.tar.gz"
      sha256 "$darwin_amd64"
    end
  end

  on_linux do
    on_arm do
      url "$base_url/mihound-linux-arm64.tar.gz"
      sha256 "$linux_arm64"
    end
    on_intel do
      url "$base_url/mihound-linux-amd64.tar.gz"
      sha256 "$linux_amd64"
    end
  end

  def install
    bin.install "mihound"
    doc.install "LICENSE", "THIRD-PARTY-NOTICES.txt", "RUST-COPYRIGHT.html"
  end
EOF
if [[ $version == 2.3.0 ]]; then
  cat >> "$preview" <<'EOF'

  def caveats
    <<~EOS
      Upgrading from mihomo-rs? Check your existing kernel before starting another.
        mihound config path --json
        mihound service status

      MiHound reuses ~/.config/mihomo-rs when ~/.config/mihound is absent.
      If both exist, select the intended directory with MIHOMO_HOME.
      For a legacy process, use --controller for live queries. Keep mihomo-rs
      until your scripts and startup jobs use mihound.
    EOS
  end
EOF
fi
echo end >> "$preview"

if [[ $current == "$version" ]]; then
  if ! cmp -s "$preview" "$formula"; then
    echo "Refusing to replace an existing MiHound $version Formula with different content" >&2
    exit 1
  fi
  exit 0
fi
mkdir -p "$(dirname "$formula")"
cat "$preview" > "$formula"
