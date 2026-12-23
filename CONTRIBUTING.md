# Contributing to MiHound

MiHound has two entry points. The [Rust SDK](https://crates.io/crates/mihound) lets applications integrate mihomo. The [CLI](cli/) uses that SDK to manage mihomo from a terminal.

## Build from source

Use stable Rust with rustfmt and Clippy. From a fresh checkout, build both packages and inspect the CLI.

```sh
git clone https://github.com/DINGDANGMAOUP/mihound.git
cd mihound
cargo build --locked --workspace
cargo run --locked -p mihound-cli -- --help
```

The SDK defaults to controller access. Enable `local` for profile management, core downloads and process control. The CLI enables `local`, so a workspace build alone can hide an accidental feature dependency.

## Check your change

Run the relevant checks from the repository root. [CI](.github/workflows/ci.yml) also builds on Linux, macOS and Windows.

```sh
cargo fmt --all -- --check
cargo clippy --locked -p mihound --no-default-features --lib --examples -- -D warnings
cargo clippy --locked --workspace --all-features --lib --bins --examples -- -D warnings
cargo check --locked -p mihound --lib --features local
```

For API changes, build the docs with and without local management.

```sh
cargo doc --locked -p mihound --no-default-features --no-deps
cargo doc --locked -p mihound --features local --no-deps
```

Use the [runnable examples](examples/README.md) with a disposable mihomo instance. Bind its controller to loopback, set a separate secret and choose an isolated `MIHOMO_HOME` for local changes. Record what you actually ran, then stop the processes you started.

## Open a pull request

Keep changes focused. Describe the user-visible result, how you verified it and any migration impact. Update the [English](README.md) and [Chinese](README_CN.md) guides together when commands or APIs change.

The [SDK workflow](.github/workflows/release-sdk.yml) uses `sdk-v*` tags for crates.io. The [CLI workflow](.github/workflows/release-cli.yml) uses `cli-v*` tags for GitHub downloads and the [Homebrew tap](https://github.com/DINGDANGMAOUP/homebrew-mihound). Pushing a release tag can publish a version. Use the normal branch checks for contributions.

Remove secrets, subscription URLs and private configuration before sharing output. Report vulnerabilities [privately](SECURITY.md).
