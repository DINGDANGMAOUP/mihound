# MiHound · Rust SDK and CLI for mihomo

English · [简体中文](README_CN.md)

MiHound **2.3.0** (formerly **mihomo-rs**) manages [mihomo (Clash.Meta)](https://wiki.metacubex.one/en/) proxy services. Use the **CLI** to run a local core or control an existing one from your terminal. Use the **Rust SDK** to build a desktop GUI with proxy selection, live traffic and connection management.

[![CLI release](https://img.shields.io/github/v/release/DINGDANGMAOUP/mihound?label=CLI)](https://github.com/DINGDANGMAOUP/mihound/releases/latest)
[![Rust SDK on crates.io](https://img.shields.io/crates/v/mihound.svg?label=Rust%20SDK)](https://crates.io/crates/mihound)
[![API docs](https://docs.rs/mihound/badge.svg)](https://docs.rs/mihound/)
[![CI](https://github.com/DINGDANGMAOUP/mihound/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/DINGDANGMAOUP/mihound/actions/workflows/ci.yml)
[![MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[Install the CLI](#install-the-cli) · [Control mihomo](#control-mihomo) · [Rust SDK](#rust-sdk) · [Migrate from mihomo-rs](#migrate-from-mihomo-rs)

## Install the CLI

### Homebrew

```sh
brew install dingdangmaoup/mihound/mihound
mihound --version
```

The [Homebrew tap](https://github.com/DINGDANGMAOUP/homebrew-mihound) installs the `mihound` command. For this release, expect `mihound 2.3.0`. To upgrade the CLI, run `brew update` followed by `brew upgrade dingdangmaoup/mihound/mihound`. The [`mihound` crate](https://crates.io/crates/mihound/2.3.0) ships the SDK separately.

### Prebuilt binaries

Download the archive for your platform and its matching `.sha256` file from [CLI 2.3.0](https://github.com/DINGDANGMAOUP/mihound/releases/tag/cli-v2.3.0). Verify the archive before extracting it, then put `mihound` or `mihound.exe` on your `PATH`.

Choose `arm64` for Apple silicon or Linux ARM64 and `amd64` for Intel or AMD x86-64. Run the matching check in your download directory, substituting the filename if needed.

- **macOS** · `shasum -a 256 -c mihound-darwin-arm64.tar.gz.sha256`
- **Linux** · `sha256sum -c mihound-linux-amd64.tar.gz.sha256`
- **Windows x64** · Compare `Get-FileHash .\mihound-windows-amd64.exe.zip` in PowerShell with the SHA-256 file.

**From source** · Check out `cli-v2.3.0` and run `cargo install --locked --path cli` at the repository root with Rust 1.95 or later.

## Control mihomo

**Upgrading from mihomo-rs?** [Check the existing service first](#migrate-from-mihomo-rs) to avoid starting a second core. Choose either a running controller or a new local core. The commands below use a POSIX shell.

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

The CLI checks `--controller` first, then `MIHOMO_CONTROLLER`, then the local service. Clearing the variables here directs live queries to the local core.

- `mihound version update` downloads and selects the latest stable **mihomo core** for the next start. If GitHub rate-limits downloads, use `mihound version list` and `mihound version use VERSION` to select an installed core, or retry after the indicated wait.
- On first start in an empty data directory, MiHound creates a basic profile with HTTP on `7890` and SOCKS on `7891`. `service status` shows the local PID and controller address. `service info` reads live settings.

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

Replace `Route` with a selectable group from `proxy groups` and `Tokyo` with one of its members. The delay probe measures latency in milliseconds and bypasses inbound routing rules.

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

## Rust SDK

### Read a running controller

In a new Rust binary project, use this `[dependencies]` section in `Cargo.toml`. The SDK includes HTTP and WebSocket support by default.

```toml
[dependencies]
mihound = "2.3.0"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

Put this in `src/main.rs` to fetch the core version and current proxy selections concurrently.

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

```sh
MIHOMO_CONTROLLER=http://127.0.0.1:9090 cargo run
```

`MihomoClient::from_env()` requires `MIHOMO_CONTROLLER` and reads the optional `MIHOMO_SECRET`. Reuse the client across views. If your app already has the connection details, [`MihomoClient::new(endpoint, secret)`](https://docs.rs/mihound/2.3.0/mihound/core/struct.MihomoClient.html#method.new) accepts an HTTP(S) URL, Unix socket or Windows named pipe.

### Manage a local core from a desktop app

Keep Tokio and replace the `mihound` dependency with the following line to manage profiles, core versions and local processes.

```toml
mihound = { version = "2.3.0", features = ["local"] }
```

To attach to a service started by the MiHound CLI, replace `MihomoClient::from_env()?` in the first example with [`mihound::MihomoHome::from_env()?.client().await?`](https://docs.rs/mihound/2.3.0/mihound/struct.MihomoHome.html#method.client).

To run your own core, put a trusted `mihomo` executable and `work.yaml` in the working directory. Use free ports and a dedicated app data directory. This example starts and stops a single process without downloading a core.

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

In a GUI, keep `run` in app state. Use `run.client` when the profile exposes a controller. On exit, `stop_if_current` only stops the process your window started.

| Desktop task | Runnable Rust example |
| --- | --- |
| Update traffic, memory and connection counts | [Live dashboard](examples/12_desktop_dashboard.rs) |
| Measure latency and confirm a switch | [Delay progress](examples/10_delay_progress.rs) · [Select a proxy](examples/13_select_proxy.rs) |
| Inspect rules and active connections | [Routing](examples/09_routing.rs) · [Connection filters](examples/06_connection_queries.rs) |
| Manage app-owned files and processes (`local`) | [Profile editor](examples/15_profile_editor.rs) · [Bundled core](examples/11_bundled_kernel.rs) |

With `MIHOMO_CONTROLLER` set, run `cargo run --locked -p mihound --example 12_desktop_dashboard` from this repository. See the [2.3.0 API reference](https://docs.rs/mihound/2.3.0/mihound/) for all methods and features.

## Migrate from mihomo-rs

### CLI and Homebrew

Keep `mihomo-rs` installed while you [install MiHound](#install-the-cli) alongside it. The old Homebrew formula stays on 2.2.1. If you used `cargo install mihomo-rs`, switch to Homebrew or a CLI archive. The `mihound` crate is a library.

Before starting a core, inspect the data directory, running process and selections for the next start.

```sh
mihound config path --json
mihound service status
mihound version current
mihound config current
```

1. **Back up the data.** Check the `home` and `path` fields. `MIHOMO_HOME` explicitly selects the data directory. Otherwise MiHound prefers `~/.config/mihound` and reuses `~/.config/mihomo-rs` when only the old directory exists. No files are moved. `MIHOMO_CONFIGS_DIR` overrides just the profile directory.
2. **Choose the right directory.** If both exist and you want the old one, run `export MIHOMO_HOME="$HOME/.config/mihomo-rs"` and repeat the checks. Set the same variable in your startup job.
3. **Take over a running service.** If status shows `Legacy`, use [an explicit controller](#connect-to-a-running-controller) for live queries. Run `mihound config check` and pause any automatic relaunch of the old command. Allow a brief interruption for `mihound service restart`. Omit `--current` on the first takeover.
4. **Switch scripts and startup jobs.** Clear any controller overrides with `unset MIHOMO_CONTROLLER MIHOMO_SECRET`. Check `mihound service status` and `mihound service info`. Keep only one supervisor active. Remove the old command once all callers use `mihound`.

For automated downloads, pin the [old assets](https://github.com/DINGDANGMAOUP/mihound/releases/tag/v2.2.1) to `releases/download/v2.2.1/<original-filename>`. When switching, update both the tag (`cli-v2.3.0`) and filename (`mihound-*`).

### Rust applications

Existing apps can stay on [mihomo-rs 2.2.1](https://crates.io/crates/mihomo-rs/2.2.1). Pin old Git dependencies to `v2.2.1`. To migrate, replace the dependency with [`mihound`](#rust-sdk) and change `mihomo_rs::` imports to `mihound::`. Review the calls as well. Use `MihomoClient` for live operations. For local management, enable `local` and use `MihomoHome` to access `home.profiles()`, `home.versions()` and `home.service()`.

[Migration announcement](https://github.com/DINGDANGMAOUP/mihound/issues/205) · [Original 2.2.1 README](https://github.com/DINGDANGMAOUP/mihound/blob/v2.2.1/README.md) · [MIT license](LICENSE)
