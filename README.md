# MiHound · Rust SDK and CLI for mihomo

English · [简体中文](https://github.com/DINGDANGMAOUP/mihound/blob/main/README_CN.md)

**MiHound** (formerly **mihomo-rs**) manages [mihomo (Clash.Meta)](https://wiki.metacubex.one/en/) proxy services. Use the **Rust SDK** to integrate the mihomo controller API into a desktop GUI, or use the **CLI** to switch proxies, measure latency and inspect live connections from your terminal.

[![Rust SDK on crates.io](https://img.shields.io/crates/v/mihound.svg?label=Rust%20SDK)](https://crates.io/crates/mihound)
[![API docs](https://docs.rs/mihound/badge.svg)](https://docs.rs/mihound/)
[![CLI release](https://img.shields.io/github/v/release/DINGDANGMAOUP/mihound?filter=cli-v%2A&label=GitHub)](https://github.com/DINGDANGMAOUP/mihound/releases/latest)
[![CI](https://github.com/DINGDANGMAOUP/mihound/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/DINGDANGMAOUP/mihound/actions/workflows/ci.yml)
[![MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/DINGDANGMAOUP/mihound/blob/main/LICENSE)

[Rust SDK](https://github.com/DINGDANGMAOUP/mihound#rust-sdk) · [Install the CLI](https://github.com/DINGDANGMAOUP/mihound#install-the-cli) · [Control mihomo](https://github.com/DINGDANGMAOUP/mihound#control-mihomo) · [Migrate from mihomo-rs](https://github.com/DINGDANGMAOUP/mihound#migrate-from-mihomo-rs)

The SDK and CLI ship independently. [Rust SDK 2.3.1](https://crates.io/crates/mihound/2.3.1) adds the missing README on crates.io. [MiHound CLI 2.3.0](https://github.com/DINGDANGMAOUP/homebrew-mihound) is still current. If you already have the CLI, you can keep it.

## Rust SDK

### Connect to a mihomo controller

The SDK connects to a running mihomo instance over HTTP and WebSocket. The CLI is optional. If you need a core for local development, [start one with the CLI](https://github.com/DINGDANGMAOUP/mihound#start-a-local-core).

Run `cargo add mihound@2.3.1` in an existing Tokio app. For a new Rust binary, add both dependencies to `Cargo.toml`.

```toml
[dependencies]
mihound = "2.3.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Put this in `src/main.rs` to load the core version and proxy groups concurrently. Each row shows a group and its current selection.

```rust
use mihound::{MihomoClient, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let client = MihomoClient::from_env()?;
    let (version, proxies) = tokio::try_join!(client.get_version(), client.get_proxies())?;

    println!("mihomo {}", version.version);
    for group in proxies.groups() {
        println!("{} -> {}", group.name, group.now.unwrap_or("-"));
    }
    Ok(())
}
```

Set `MIHOMO_CONTROLLER` to the control API address from `external-controller`. Use your own port if it differs from `9090`. If the controller requires authentication, supply `MIHOMO_SECRET` through your secret manager.

```sh
MIHOMO_CONTROLLER=http://127.0.0.1:9090 cargo run
```

Reuse the client across views. If your app already has the connection details, [`MihomoClient::new(endpoint, secret)`](https://docs.rs/mihound/2.3.1/mihound/core/struct.MihomoClient.html#method.new) accepts an HTTP(S) URL, Unix socket or Windows named pipe.

### Manage a local core from a desktop GUI

Enable `local` to manage YAML profiles, core versions and processes. Keep Tokio and replace the `mihound` dependency in `Cargo.toml`.

```toml
mihound = { version = "2.3.1", features = ["local"] }
```

**Attach to the CLI's service.** Replace `MihomoClient::from_env()?` in the first example with [`mihound::MihomoHome::from_env()?.client().await?`](https://docs.rs/mihound/2.3.1/mihound/struct.MihomoHome.html#method.client). This resolves the controller of the running process, even if a different profile is selected for the next start.

**Run a bundled core.** Put a trusted `mihomo` executable and a `work.yaml` profile with free ports in the working directory. On Windows, use `./mihomo.exe`. This example validates the profile, starts one process and stops it on exit.

```rust
use mihound::{KernelLaunch, MihomoHome, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let home = MihomoHome::at("./app-data")?;
    let launch = KernelLaunch::new("./mihomo", "./work.yaml");
    launch.check().await?;

    let service = home.service();
    let run = service.start_with(&launch).await?;
    println!("mihomo PID {}", run.record.pid);

    service.stop_if_current(&run.record).await?;
    run.wait().await?;
    Ok(())
}
```

Keep `run` in application state while the GUI is open. If the profile enables a controller, use `run.client` for live operations. Calling `stop_if_current` on exit leaves any replacement process running.

### Rust examples for desktop apps

| Desktop task | Runnable Rust example |
| --- | --- |
| Update traffic, memory and connection counts | [Live dashboard](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/12_desktop_dashboard.rs) |
| Measure latency and confirm a switch | [Delay progress](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/10_delay_progress.rs) · [Select a proxy](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/13_select_proxy.rs) |
| Inspect rules and active connections | [Routing](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/09_routing.rs) · [Connection filters](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/06_connection_queries.rs) |
| Manage app-owned files and processes (`local`) | [Profile editor](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/15_profile_editor.rs) · [Bundled core](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/11_bundled_kernel.rs) |

From the repository root, set `MIHOMO_CONTROLLER` and run `cargo run --locked -p mihound --example 12_desktop_dashboard` to see three updates. Browse the [SDK 2.3.1 API reference](https://docs.rs/mihound/2.3.1/mihound/) for the full feature set.

## Install the CLI

The `mihound` crate on crates.io contains the SDK only. Choose **one** installation method for the `mihound` command. The mihomo core is installed separately.

### Homebrew

On macOS or Linux, install from the [MiHound tap](https://github.com/DINGDANGMAOUP/homebrew-mihound).

```sh
brew install dingdangmaoup/mihound/mihound
mihound --version
```

To upgrade the CLI, run `brew update` followed by `brew upgrade dingdangmaoup/mihound/mihound`. Use `mihound version update` to update the mihomo core separately.

### Prebuilt binaries

Download the archive for your platform and its matching `.sha256` file from [CLI 2.3.0](https://github.com/DINGDANGMAOUP/mihound/releases/tag/cli-v2.3.0). Verify the archive before extracting it, then put `mihound` or `mihound.exe` on your `PATH`.

Choose `arm64` for Apple silicon or Linux ARM64 and `amd64` for Intel or AMD x86-64. Run the matching check in your download directory, substituting the filename if needed.

- **macOS** · `shasum -a 256 -c mihound-darwin-arm64.tar.gz.sha256`
- **Linux** · `sha256sum -c mihound-linux-amd64.tar.gz.sha256`
- **Windows x64** · Compare `Get-FileHash .\mihound-windows-amd64.exe.zip` in PowerShell with the SHA-256 file.

### From source with Cargo

With Rust 1.95 or later, install the CLI directly from its Git tag.

```sh
cargo install --git https://github.com/DINGDANGMAOUP/mihound.git --tag cli-v2.3.0 --locked mihound-cli
mihound --version
```

If you already checked out `cli-v2.3.0`, run `cargo install --locked --path cli` from the repository root.

## Control mihomo

**Upgrading from mihomo-rs?** [Check your existing service](https://github.com/DINGDANGMAOUP/mihound#migrate-from-mihomo-rs) before starting another core. The following examples use a POSIX shell. Choose the setup that matches your environment.

### Connect to a running controller

Use the `external-controller` address from your mihomo configuration. In this example, port `9090` serves the control API. Applications send proxy traffic to a separate port.

```sh
export MIHOMO_CONTROLLER=http://127.0.0.1:9090
mihound service info
mihound proxy groups
```

For authenticated access, set `MIHOMO_SECRET` alongside `MIHOMO_CONTROLLER` through your secret manager. To target a different controller for one command, pass the **name** of its secret variable. An explicit `--controller` ignores `MIHOMO_SECRET` unless you name it with `--secret-env`.

```sh
mihound --controller https://controller.example.org --secret-env OFFICE_TOKEN service info
```

### Start a local core

```sh
unset MIHOMO_CONTROLLER MIHOMO_SECRET
mihound version update &&
  mihound service start &&
  mihound service status &&
  mihound service info
```

The CLI checks `--controller` first, then `MIHOMO_CONTROLLER`, then the local service. Clearing the variables here directs live queries to the local core. `service status` always checks the local process record. Use `service info` to query the controller.

- `mihound version update` downloads and selects the latest stable **mihomo core** for the next start. If GitHub rate-limits downloads, wait for the retry time or run `mihound version list` and `mihound version use VERSION` to select an installed core.
- On first start in an empty data directory, MiHound creates a basic profile with HTTP on `7890` and SOCKS on `7891`. `service status` shows the local PID and controller address. `service info` reads live settings.

### Install a core manually

If the first download hits GitHub's rate limit, choose a binary for your platform from the [mihomo releases](https://github.com/MetaCubeX/mihomo/releases). MiHound makes anonymous requests. You can download the file with a signed-in GitHub CLI instead. For example, on an Apple silicon Mac, run these commands in an empty directory.

```sh
gh release download v1.19.35 --repo MetaCubeX/mihomo --pattern mihomo-darwin-arm64-v1.19.35.gz
shasum -a 256 mihomo-darwin-arm64-v1.19.35.gz
```

1. Compare the SHA-256 with the digest for that file on the [v1.19.35 release page](https://github.com/MetaCubeX/mihomo/releases/tag/v1.19.35) before unpacking it.
2. Run `mihound config path --json` and locate `home`. Put the verified executable at `<home>/versions/v1.19.35/mihomo` (`mihomo.exe` on Windows). On macOS and Linux, make it executable with `chmod +x`.
3. Run `mihound version use v1.19.35`, then `mihound service start`. When using another version, use the same tag in the path and the command.

### Import a mihomo profile

Save a trusted mihomo profile as `work.yaml`. Download subscription YAML separately to keep tokens out of shell history. With the local service running, import, validate and activate the profile.

```sh
mihound config import work ./work.yaml &&
  mihound config check work &&
  mihound config use work &&
  mihound service restart
```

`config import` also accepts stdin (`mihound config import work < ./work.yaml`). `config use` selects the next profile. `service restart` applies it, while `service reload` rereads the running profile. If the service is stopped, finish with `mihound service start`.

If `mihound service status` shows `Controller: disabled`, the core can still forward traffic. For live commands, enable a controller in the profile, for example `external-controller: 127.0.0.1:9090` on a free port, then restart.

### Switch proxies and inspect traffic

Replace `Route` with a selectable group shown by `proxy groups` and `Tokyo` with one of its members. The delay probe measures latency in milliseconds. It bypasses inbound routing rules.

```sh
mihound proxy groups
mihound proxy list --group "Route"
mihound proxy test --group "Route" --timeout 3000
mihound proxy switch "Route" "Tokyo"
mihound proxy current
```

Send a request through the proxy port, then check which rules target the group and which open connections actually use it. A rule hit records a routing decision even if the connection later fails.

```sh
mihound rule list --proxy "Route" --limit 10
mihound connection list --chain "Route" --json
mihound service traffic --count 3 --json
```

To close one connection, copy its ID into `mihound connection close --id ID`. The traffic command emits one JSON object per sample. Use `mihound --help` to explore commands, `mihound doctor run` for diagnostics and `mihound service stop` to stop a locally managed core.

## Migrate from mihomo-rs

### Rust applications

Existing apps can stay on [mihomo-rs 2.2.1](https://crates.io/crates/mihomo-rs/2.2.1). Pin old Git dependencies to `v2.2.1`. When you migrate, replace the dependency with [`mihound`](https://github.com/DINGDANGMAOUP/mihound#rust-sdk) and change `mihomo_rs::` imports to `mihound::`. The API also changed.

- For controller access, use `MihomoClient`. For example, `client.get_proxies().await?` returns the proxy groups and their members.
- For local management, enable `local` and use `MihomoHome` to access `home.profiles()`, `home.versions()` and `home.service()`.

### CLI and Homebrew

Keep `mihomo-rs` while you [install MiHound](https://github.com/DINGDANGMAOUP/mihound#install-the-cli) alongside it. The [old Homebrew formula](https://github.com/DINGDANGMAOUP/homebrew-mihomo-rs) stays on 2.2.1. `brew upgrade mihomo-rs` cannot switch formulas. If both are installed with Homebrew, check them with `brew list --versions mihomo-rs mihound`. If you used `cargo install mihomo-rs`, use the [Git installation command](https://github.com/DINGDANGMAOUP/mihound#from-source-with-cargo) above.

Before starting a core, inspect the data directory, running process and selections for the next start.

```sh
mihound config path --json
mihound service status
mihound version current
mihound config current
```

1. **Back up the data.** Check the `home` and `path` fields. `MIHOMO_HOME` explicitly selects the data directory. Otherwise MiHound prefers `~/.config/mihound` and reuses `~/.config/mihomo-rs` when only the old directory exists. No files are moved. `MIHOMO_CONFIGS_DIR` overrides just the profile directory.
2. **Choose the right directory.** If both exist and you want the old one, run `export MIHOMO_HOME="$HOME/.config/mihomo-rs"` and repeat the checks. Set the same variable in your startup job.
3. **Take over a running service.** If status shows `Legacy`, use [an explicit controller](https://github.com/DINGDANGMAOUP/mihound#connect-to-a-running-controller) for live queries. Run `mihound config check` and pause any automatic relaunch of the old command. Allow a brief interruption for `mihound service restart`. Omit `--current` on the first takeover.
4. **Switch scripts and startup jobs.** Clear any controller overrides with `unset MIHOMO_CONTROLLER MIHOMO_SECRET`. Check `mihound service status` and `mihound service info`. Keep only one supervisor active. Remove the old command once all callers use `mihound`.

### Git remotes and automated downloads

If `origin` points to the old upstream repository over HTTPS, run `git remote set-url origin https://github.com/DINGDANGMAOUP/mihound.git`. Keep your fork's URL if you use one.

Pin [old assets](https://github.com/DINGDANGMAOUP/mihound/releases/tag/v2.2.1) to `releases/download/v2.2.1/<original-filename>`. When switching, update both the tag (`cli-v2.3.0`) and filename (`mihound-*`). Tags starting with `sdk-v` identify Rust sources and have no CLI downloads.

[Migration announcement](https://github.com/DINGDANGMAOUP/mihound/issues/205) · [Original 2.2.1 README](https://github.com/DINGDANGMAOUP/mihound/blob/v2.2.1/README.md) · [MIT license](https://github.com/DINGDANGMAOUP/mihound/blob/main/LICENSE)
