#!/usr/bin/env bash
set -euo pipefail

license="$PWD/LICENSE"
sdk_version=${2:?Pass the SDK manifest version used to build the CLI}
cd "$1"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
notices=(LICENSE THIRD-PARTY-NOTICES.txt RUST-COPYRIGHT.html)

for platform in darwin-amd64 darwin-arm64 linux-amd64 linux-arm64 windows-amd64; do
  if [[ $platform == windows-amd64 ]]; then
    archive="mihound-$platform.exe.zip"
    binary=mihound.exe
    entries=$(unzip -Z1 "$archive" | sort)
  else
    archive="mihound-$platform.tar.gz"
    binary=mihound
    entries=$(tar -tzf "$archive" | sort)
    if ! tar -tvzf "$archive" | awk '
      $NF == "mihound" { if ($1 != "-rwxr-xr-x") exit 1; next }
      $1 != "-rw-r--r--" { exit 1 }
    '; then
      echo "Expected 0755 for mihound and 0644 for the notices in $archive" >&2
      exit 1
    fi
  fi
  if [[ $entries != "$(printf '%s\n' "$binary" "${notices[@]}" | sort)" ]]; then
    echo "Expected only $binary and the three license files in $archive" >&2
    exit 1
  fi
  for name in "$binary" "${notices[@]}"; do
    if [[ $platform == windows-amd64 ]]; then
      unzip -p "$archive" "$name" > "$stage/$name"
    else
      tar -xOzf "$archive" "$name" > "$stage/$name"
    fi
    [[ -s $stage/$name ]] || { echo "Empty $name in $archive" >&2; exit 1; }
  done
  tr -d '\r' < "$stage/LICENSE" | cmp - "$license"
  if ! tr -d '\r' < "$stage/THIRD-PARTY-NOTICES.txt" | grep -Fx "  mihound $sdk_version" >/dev/null; then
    echo "Expected SDK mihound $sdk_version in $archive notices" >&2
    exit 1
  fi

  # A checksum alone cannot detect archives labelled for the wrong CPU.
  kind=$(file -b "$stage/$binary")
  case "$platform:$kind" in
    darwin-amd64:Mach-O*x86_64*|darwin-arm64:Mach-O*arm64*) ;;
    linux-amd64:ELF*64-bit*x86-64*|linux-arm64:ELF*64-bit*aarch64*) ;;
    windows-amd64:PE32+*x86-64*) ;;
    *) echo "Wrong binary in $archive: $kind" >&2; exit 1 ;;
  esac
  if [[ -f $archive.sha256 ]]; then
    shasum -a 256 "$archive" | cmp - "$archive.sha256" || {
      echo "Existing checksum does not match $archive" >&2
      exit 1
    }
  else
    shasum -a 256 "$archive" > "$archive.sha256"
  fi
done

# The release step uploads dist/*, including any unexpected files.
files=(*)
(( ${#files[@]} == 10 )) || { echo "Expected five archives and five checksums" >&2; exit 1; }
shasum -a 256 -c ./*.sha256
