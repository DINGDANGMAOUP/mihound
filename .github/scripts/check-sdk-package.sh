#!/usr/bin/env bash
set -euo pipefail

cargo package --locked -p mihound
sdk=$(cargo metadata --no-deps --locked --format-version 1 |
  jq -er '.target_directory as $root | .packages[] | select(.name == "mihound") |
    "\($root)/package/\(.name)-\(.version)"')

# Check the archive against tracked SDK files plus Cargo's own metadata.
{
  printf '%s\n' .cargo_vcs_info.json Cargo.lock Cargo.toml Cargo.toml.orig
  git ls-files LICENSE README.md 'src/*.rs' 'examples/*.rs'
} | sort | diff -u - <(tar -tzf "$sdk.crate" | cut -d/ -f2- | sort)

# Cargo unpacks the actual archive for verification. Inspect that copy in isolation.
jq -e --arg commit "$(git rev-parse HEAD)" '.git.sha1 == $commit' \
  "$sdk/.cargo_vcs_info.json" >/dev/null || {
  echo "The SDK archive does not match the checked-out commit" >&2
  exit 1
}
for name in LICENSE README.md examples/*.rs; do
  cmp "$name" "$sdk/$name"
done
if ! grep -q '[^[:space:]]' "$sdk/README.md"; then
  echo "The crates.io README is empty" >&2
  exit 1
fi
if [[ -d "$sdk/cli" || -e "$sdk/src/main.rs" ]] ||
   grep -Eq '^name = "(mihound-cli|clap|crossterm|env_logger|unicode-width)"$' "$sdk/Cargo.lock"; then
  echo "CLI files or dependencies found in the SDK archive" >&2
  exit 1
fi
cargo metadata --manifest-path "$sdk/Cargo.toml" --locked --no-deps --format-version 1 |
  jq -e '.packages | length == 1 and (.[0] |
    .name == "mihound" and .publish == ["crates-io"] and .readme == "README.md" and
    .features.default == [] and
    any(.targets[]; .kind == ["lib"] and .name == "mihound") and
    all(.targets[]; .kind == ["lib"] or .kind == ["example"]) and
    all(.dependencies[]; .name != "anyhow"))'
cargo check --manifest-path "$sdk/Cargo.toml" --locked --examples --no-default-features
cargo check --manifest-path "$sdk/Cargo.toml" --locked --lib --examples --features local
