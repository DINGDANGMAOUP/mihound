#!/usr/bin/env bash
set -euo pipefail

case "$1" in
  sdk) package=mihound ;;
  cli) package=mihound-cli ;;
  *) echo "Expected sdk or cli" >&2; exit 1 ;;
esac

metadata=$(cargo metadata --locked --no-deps --format-version 1)
version_of() {
  jq -er --arg name "$1" '.packages[] | select(.name == $name) | .version' <<< "$metadata"
}
version=$(version_of "$package")
tag="$1-v$version"
repo=$(jq -er '.packages[] | select(.name == "mihound") | .repository' <<< "$metadata")
if [[ $1 == cli ]]; then
  jq -e '.workspace_root as $root | .packages[] | select(.name == "mihound-cli") |
    .publish == [] and any(.targets[]; .kind == ["bin"] and .name == "mihound") and
    any(.dependencies[]; .name == "mihound" and .kind == null and .path == $root and
      (.features | index("local")) != null)' \
    <<< "$metadata" >/dev/null || {
    echo "Expected a non-publishable mihound binary using the workspace SDK with local enabled" >&2
    exit 1
  }
fi
if [[ $2 != --preview && $2 != "$tag" ]]; then
  echo "Expected $tag for $package, got $2" >&2
  exit 1
fi

stable=false
if [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  stable=true
  # The first stable tags must point at the renamed repository in both channels.
  if [[ $2 != --preview && -n ${GITHUB_REPOSITORY:-} ]]; then
    if ! grep -Fqix "https://github.com/$GITHUB_REPOSITORY" <<< "$repo"; then
      echo "Release repository $GITHUB_REPOSITORY does not match $repo in Cargo.toml" >&2
      exit 1
    fi
  fi
fi

echo "stable=$stable"
echo "tag=$tag"
echo "repository=${repo#https://github.com/}"
echo "version=$version"
echo "sdk_version=$(version_of mihound)"
