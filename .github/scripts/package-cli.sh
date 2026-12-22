#!/usr/bin/env bash
set -euo pipefail

target=$1
archive=$2
version=$3
out="${CARGO_TARGET_DIR:-target}/$target/release"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

# Fetch once so license detection can run entirely on the locked crate sources.
cargo fetch --locked

# Keep the builder's absolute paths out of panic locations, even after strip.
workspace=$PWD
registry=${CARGO_HOME:-$HOME/.cargo}
sysroot=$(rustc --print sysroot)
if [[ $target == *-windows-* ]]; then
  workspace=$(cygpath -w "$workspace")
  registry=$(cygpath -w "$registry")
fi
# Cargo's encoded form keeps a path with spaces in a single argument.
flags=${RUSTFLAGS:-}
flags=${CARGO_ENCODED_RUSTFLAGS:-${flags// /$'\x1f'}}
flags+=${flags:+$'\x1f'}"--remap-path-prefix=$workspace=/mihound"
flags+=$'\x1f'"--remap-path-prefix=$registry=/cargo"
flags+=$'\x1f'"--remap-path-prefix=$sysroot=/rust"
CARGO_ENCODED_RUSTFLAGS="$flags" cargo build --locked --release -p mihound-cli --bin mihound --target "$target"
cp LICENSE "$stage/"
cp "$sysroot/share/doc/rust/COPYRIGHT-library.html" "$stage/RUST-COPYRIGHT.html"
cargo about generate --frozen --fail --manifest-path cli/Cargo.toml --target "$target" \
  --output-file "$stage/THIRD-PARTY-NOTICES.txt" cli/notices.hbs

if [[ $target == *-linux-musl ]]; then
  headers=$(readelf -l -d "$out/mihound")
  if grep -Eq 'INTERP|NEEDED' <<< "$headers"; then
    echo "A Linux archive must run independently of the build host's libc" >&2
    exit 1
  fi
  printf '\n\nmusl libc\n\n' >> "$stage/THIRD-PARTY-NOTICES.txt"
  cat /usr/share/doc/musl/copyright >> "$stage/THIRD-PARTY-NOTICES.txt"
fi

licenses=(LICENSE THIRD-PARTY-NOTICES.txt RUST-COPYRIGHT.html)
if [[ $target == *-windows-* ]]; then
  cp "$out/mihound.exe" "$stage/"
  [[ $("$stage/mihound.exe" --version) == "mihound $version" ]]
  (cd "$stage" && 7z a -tzip "$archive" mihound.exe "${licenses[@]}")
else
  strip -o "$stage/mihound" "$out/mihound"
  [[ $("$stage/mihound" --version) == "mihound $version" ]]
  (
    cd "$stage"
    # Normalize permissions and omit the builder's account and group.
    chmod 755 mihound
    chmod 644 "${licenses[@]}"
    COPYFILE_DISABLE=1 tar --format=ustar --numeric-owner --owner=0 --group=0 \
      -czf "$archive" mihound "${licenses[@]}"
  )
fi
mv "$stage/$archive" "$out/$archive"
