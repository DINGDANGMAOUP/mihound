#!/usr/bin/env bash
set -euo pipefail

case "$1" in
  sdk) paths=(src Cargo.toml examples) ;;
  cli) paths=(src Cargo.toml Cargo.lock cli/src cli/Cargo.toml) ;;
  *) echo "Expected sdk or cli" >&2; exit 1 ;;
esac

repo="https://github.com/${GITHUB_REPOSITORY:-DINGDANGMAOUP/mihound}"
commit=$(git rev-parse HEAD)
# Only compare reachable stable tags for this product, including the last shared release.
previous=$(git tag --merged HEAD --sort=-version:refname --list "$1-v*" v2.2.1 |
  awk -v current="$2" '
    $0 == "v2.2.1" { fallback=$0 }
    $0 != current && /^(sdk|cli)-v[0-9]+\.[0-9]+\.[0-9]+$/ && !tag { tag=$0 }
    END { print tag ? tag : fallback }')

if [[ $1 == cli ]]; then
  cat <<'NOTES'
Manage mihomo (Clash.Meta) proxy services from your terminal. The [Rust SDK](https://crates.io/crates/mihound) ships separately on crates.io.

### Install the CLI

```sh
brew install dingdangmaoup/mihound/mihound
mihound --version
```

For a specific version, download the matching archive and `.sha256` asset below. Verify the checksum before extracting the executable. The source archives contain no prebuilt command.

NOTES
  printf '[Installation and usage](%s#install-the-cli) · [中文安装指南](%s/blob/main/README_CN.md#安装-cli)\n\n' "$repo" "$repo"
else
  printf '## MiHound Rust SDK %s\n\n' "${2#*-v}"
fi
case "$2" in
  cli-v2.3.0)
    cat <<'NOTES'
### Upgrading from mihomo-rs

The old Homebrew formula stays at 2.2.1. Keep both commands until your scripts and startup jobs use `mihound`. [Migration guide · 迁移公告](https://github.com/DINGDANGMAOUP/mihound/issues/205)

```sh
mihound config path --json
mihound service status
```

- MiHound reuses `~/.config/mihomo-rs` if `~/.config/mihound` is absent. If both exist, set `MIHOMO_HOME` to the directory you intend to use. No files are moved.
- For a `Legacy` process, use `--controller` for live queries. Check `mihound version current`, `mihound config current` and `mihound config check` before taking over. Pause the old supervisor and run `mihound service restart` without `--current` only when a brief interruption is acceptable.
- Pin scripts that still need the [2.2.1 binaries](https://github.com/DINGDANGMAOUP/mihound/releases/tag/v2.2.1) to `releases/download/v2.2.1/<original-filename>`.

NOTES
    ;;
  sdk-v2.3.0)
    cat <<'NOTES'
### Migrating a Rust application from mihomo-rs

Replace the old dependency with `mihound = "2.3.0"` and import from `mihound::`. Enable the `local` feature for configuration, kernel installation and process management.

Use `MihomoClient::get_proxies` instead of `ProxyManager` and `MihomoHome::from_env()?.profiles()` for managed profiles. The CLI is distributed separately. Existing applications can stay on `mihomo-rs 2.2.1` while migrating.

NOTES
    ;;
esac
git log --no-merges --format='%s (%h)' "${previous:+$previous..}$commit" -- "${paths[@]}" |
  awk -v product="$1" '
    /^(ci|chore\(ci\))!?:/ { next }
    product == "cli" && /^[a-z]+\(examples\)!?:/ { next }
    !printed { print "### Changes\n"; printed=1 }
    { print "- " $0 }'

if [[ -n $previous ]]; then
  printf '\n[Compare with %s](%s/compare/%s...%s)\n' "$previous" "$repo" "$previous" "$commit"
fi
printf '\nBuilt from [%s](%s/commit/%s) with SDK manifest version %s.\n' "${commit:0:12}" "$repo" "$commit" "$3"
