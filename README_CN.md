# MiHound · 管理 mihomo 的 Rust SDK 和命令行工具

[English](https://github.com/DINGDANGMAOUP/mihound/blob/main/README.md) · 简体中文

**MiHound**（原 **mihomo-rs**）用于管理和控制 [mihomo（Clash.Meta）](https://wiki.metacubex.one/) 代理服务。用 **Rust SDK** 将 mihomo 控制器 API 集成到桌面 GUI 中，展示节点、实时流量和连接。用 **CLI** 在终端切换节点、测量延迟和排查连接。

[![Rust SDK on crates.io](https://img.shields.io/crates/v/mihound.svg?label=Rust%20SDK)](https://crates.io/crates/mihound)
[![API docs](https://docs.rs/mihound/badge.svg)](https://docs.rs/mihound/)
[![CLI release](https://img.shields.io/github/v/release/DINGDANGMAOUP/mihound?filter=cli-v%2A&label=GitHub)](https://github.com/DINGDANGMAOUP/mihound/releases/latest)
[![CI](https://github.com/DINGDANGMAOUP/mihound/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/DINGDANGMAOUP/mihound/actions/workflows/ci.yml)
[![MIT](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/DINGDANGMAOUP/mihound/blob/main/LICENSE)

[Rust SDK](#rust-sdk) · [安装 CLI](#安装-cli) · [管理 mihomo](#管理-mihomo) · [从 mihomo-rs 迁移](#从-mihomo-rs-迁移)

SDK 和 CLI 独立发布。[Rust SDK 2.3.1](https://crates.io/crates/mihound/2.3.1) 补齐了 crates.io 缺失的 README。[MiHound CLI 2.3.0](https://github.com/DINGDANGMAOUP/homebrew-mihound) 仍是当前版本，已经安装的用户无需重装。

## Rust SDK

### 连接 mihomo 控制器

SDK 默认通过 HTTP 和 WebSocket 连接正在运行的 mihomo，无需安装 MiHound CLI。如果本地开发还没有可用的内核，可以先[用 CLI 启动一个](#启动本地内核)。

已有 Tokio 应用可以运行 `cargo add mihound@2.3.1`。新建 Rust 二进制项目时，在 `Cargo.toml` 中添加这两个依赖。

```toml
[dependencies]
mihound = "2.3.1"
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

将下面的代码放入 `src/main.rs`，并发查询内核版本和策略组。每行会显示一个策略组及其当前选择。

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

将 `MIHOMO_CONTROLLER` 设为配置中 `external-controller` 指定的控制器地址。示例使用 `9090` 端口，请按实际配置替换。如果控制器需要认证，通过密钥管理工具设置 `MIHOMO_SECRET`。

```sh
MIHOMO_CONTROLLER=http://127.0.0.1:9090 cargo run
```

多个界面可以复用同一个客户端。应用已持有连接信息时，可直接调用 [`MihomoClient::new(endpoint, secret)`](https://docs.rs/mihound/2.3.1/mihound/core/struct.MihomoClient.html#method.new)，支持 HTTP(S) 地址、Unix 套接字和 Windows 命名管道。

### 在桌面 GUI 中管理本地内核

启用 `local` 后，可以管理 YAML 配置、内核版本和本地进程。保留 Tokio 依赖，将 `Cargo.toml` 中的 `mihound` 依赖替换为下面这一行。

```toml
mihound = { version = "2.3.1", features = ["local"] }
```

**连接 CLI 已启动的服务。** 把第一个示例中的 `MihomoClient::from_env()?` 换成 [`mihound::MihomoHome::from_env()?.client().await?`](https://docs.rs/mihound/2.3.1/mihound/struct.MihomoHome.html#method.client)。即使已选好下次启动的配置，SDK 仍会连接当前进程的控制器。

**启动应用自带的内核。** 在工作目录准备可信的 `mihomo` 可执行文件和 `work.yaml`，确保配置中的端口空闲。Windows 下将路径改为 `./mihomo.exe`。以下示例会校验配置、启动内核，并在退出时停止这个进程。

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

在 GUI 中，将 `run` 保存在应用状态里。如果配置启用了控制器，可通过 `run.client` 操作运行中的服务。退出时调用 `stop_if_current`，避免误停其他窗口后来启动的进程。

### 桌面应用 Rust 示例

| 桌面应用场景 | 可运行的 Rust 示例 |
| --- | --- |
| 更新流量、内存和连接数 | [实时仪表盘](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/12_desktop_dashboard.rs) |
| 显示测速进度、确认节点切换结果 | [延迟测速](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/10_delay_progress.rs) · [切换节点](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/13_select_proxy.rs) |
| 查看规则和活跃连接 | [路由规则](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/09_routing.rs) · [筛选连接](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/06_connection_queries.rs) |
| 管理应用自己的文件与进程（`local`） | [配置编辑器](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/15_profile_editor.rs) · [自带内核](https://github.com/DINGDANGMAOUP/mihound/blob/sdk-v2.3.1/examples/11_bundled_kernel.rs) |

设置 `MIHOMO_CONTROLLER` 后，在本仓库根目录执行 `cargo run --locked -p mihound --example 12_desktop_dashboard`，即可看到三次数据刷新。完整的方法和功能见 [SDK 2.3.1 API 文档](https://docs.rs/mihound/2.3.1/mihound/)。

## 安装 CLI

crates.io 上的 `mihound` 只提供 SDK。安装终端命令时，从下面三种方式中任选一种。mihomo 内核需单独安装。

### Homebrew

在 macOS 或 Linux 上通过 [MiHound Tap](https://github.com/DINGDANGMAOUP/homebrew-mihound) 安装。

```sh
brew install dingdangmaoup/mihound/mihound
mihound --version
```

升级 CLI 时，依次执行 `brew update` 和 `brew upgrade dingdangmaoup/mihound/mihound`。单独升级 mihomo 内核用 `mihound version update`。

### 下载预编译程序

在 [CLI 2.3.0 发布页](https://github.com/DINGDANGMAOUP/mihound/releases/tag/cli-v2.3.0) 下载对应平台的压缩包和同名 `.sha256` 文件。先校验，再解压，将 `mihound` 或 `mihound.exe` 放到 `PATH` 包含的目录。

Apple 芯片的 Mac 和 ARM64 Linux 选 `arm64`，Intel 或 AMD 的 x86-64 设备选 `amd64`。在下载目录按平台执行校验命令，文件名按实际下载的版本替换。

- **macOS** · `shasum -a 256 -c mihound-darwin-arm64.tar.gz.sha256`
- **Linux** · `sha256sum -c mihound-linux-amd64.tar.gz.sha256`
- **Windows x64** · 在 PowerShell 执行 `Get-FileHash .\mihound-windows-amd64.exe.zip`，将结果与校验文件中的 SHA-256 对比。

### 使用 Cargo 从源码安装

使用 Rust 1.95 或更高版本，直接从 CLI 的 Git 标签安装。

```sh
cargo install --git https://github.com/DINGDANGMAOUP/mihound.git --tag cli-v2.3.0 --locked mihound-cli
mihound --version
```

如果已检出 `cli-v2.3.0`，也可在仓库根目录执行 `cargo install --locked --path cli`。

## 管理 mihomo

**已安装 mihomo-rs？** 请先[检查旧服务](#从-mihomo-rs-迁移)，避免重复启动内核。首次使用可连接已有控制器，或启动本地内核。下面的命令使用 POSIX shell。

### 连接已有控制器

使用 mihomo 配置中的 `external-controller` 地址。示例中的 `9090` 是控制器 API 端口，应用上网时使用单独的代理端口。

```sh
export MIHOMO_CONTROLLER=http://127.0.0.1:9090
mihound service info
mihound proxy groups
```

启用认证后，通过密钥管理工具同时设置 `MIHOMO_CONTROLLER` 和 `MIHOMO_SECRET`。临时操作另一个控制器时，传入存放密钥的**环境变量名**。显式指定 `--controller` 时，只会读取 `--secret-env` 指定的变量。

```sh
mihound --controller https://controller.example.org --secret-env OFFICE_TOKEN service info
```

### 启动本地内核

```sh
unset MIHOMO_CONTROLLER MIHOMO_SECRET
mihound version update &&
  mihound service start &&
  mihound service status &&
  mihound service info
```

CLI 查询实时数据时，优先使用 `--controller`，其次是 `MIHOMO_CONTROLLER`，最后才是本地托管的服务。这里先清除环境变量，确保查询的是本地内核。`service status` 始终检查本地进程记录，查询控制器请用 `service info`。

- `mihound version update` 下载最新稳定版 **mihomo 内核**，供下次启动使用。如果 GitHub 限流，可用 `mihound version list` 查看已安装的版本，再用 `mihound version use VERSION` 选用其中一个，或按提示等待后重试。
- 在空数据目录首次启动时，MiHound 会创建基础配置，HTTP 端口为 `7890`，SOCKS 端口为 `7891`。用 `service status` 查看本地进程和控制器地址，用 `service info` 查询实际运行参数。

### 手动安装内核

首次下载遇到 GitHub 限流时，可以在 [mihomo 发布页](https://github.com/MetaCubeX/mihomo/releases)选择适合自己平台的文件。MiHound 下载内核时使用匿名请求。如果已登录 GitHub CLI，也可直接用 `gh` 下载。以 Apple 芯片的 Mac 为例，在空目录中执行以下命令。

```sh
gh release download v1.19.35 --repo MetaCubeX/mihomo --pattern mihomo-darwin-arm64-v1.19.35.gz
shasum -a 256 mihomo-darwin-arm64-v1.19.35.gz
```

1. 对照 [v1.19.35 发布页](https://github.com/MetaCubeX/mihomo/releases/tag/v1.19.35)中同名文件的 SHA-256，确认一致后再解压。
2. 用 `mihound config path --json` 确认 `home` 目录。将可执行文件放到 `<home>/versions/v1.19.35/mihomo`，Windows 下文件名为 `mihomo.exe`。macOS 和 Linux 下用 `chmod +x` 赋予执行权限。
3. 运行 `mihound version use v1.19.35` 选用内核，再执行 `mihound service start`。使用其他版本时，路径和命令里的版本标签要一起替换。

### 导入 mihomo 配置

准备一份可信的 mihomo 配置 `work.yaml`。如果使用订阅，先单独下载 YAML，避免订阅地址和令牌进入命令历史。本地服务运行时，依次导入、校验、选用配置并重启。

```sh
mihound config import work ./work.yaml &&
  mihound config check work &&
  mihound config use work &&
  mihound service restart
```

`config import` 也支持标准输入（`mihound config import work < ./work.yaml`）。`config use` 只更改下次启动的配置。切换配置用 `service restart`，重新读取当前运行的配置用 `service reload`。如果服务尚未启动，最后一步改用 `mihound service start`。

如果 `mihound service status` 显示 `Controller: disabled`，内核仍可转发流量。要使用实时管理命令，请在配置里启用控制器，例如选用空闲端口设置 `external-controller: 127.0.0.1:9090`，然后重启服务。

### 切换节点与排查连接

先用 `proxy groups` 找到可手动选择的策略组，用实际组名替换 `Route`，再用组内的节点名替换 `Tokyo`。测速结果以毫秒为单位，探测请求会绕过入站路由规则。

```sh
mihound proxy groups
mihound proxy list --group "Route"
mihound proxy test --group "Route" --timeout 3000
mihound proxy switch "Route" "Tokyo"
mihound proxy current
```

让应用通过代理端口发起请求，再查看指向该策略组的规则，以及实际经过它的活跃连接。规则命中只说明内核选中了这条路由，后续连接仍可能失败。

```sh
mihound rule list --proxy "Route" --limit 10
mihound connection list --chain "Route" --json
mihound service traffic --count 3 --json
```

要断开单条连接，把它的 ID 填入 `mihound connection close --id ID`。流量命令每次采样输出一行 JSON。用 `mihound --help` 查看命令，遇到问题用 `mihound doctor run` 诊断，停止本地托管的内核用 `mihound service stop`。

## 从 mihomo-rs 迁移

### Rust 应用

现有应用可以继续使用 [mihomo-rs 2.2.1](https://crates.io/crates/mihomo-rs/2.2.1)，旧 Git 依赖请固定到 `v2.2.1`。迁移时将依赖替换为 [`mihound`](#rust-sdk)，把 `mihomo_rs::` 导入路径改为 `mihound::`，并调整相应的 API 调用。

- 通过 `MihomoClient` 访问控制器。例如，调用 `client.get_proxies().await?` 可以获取策略组及其成员。
- 管理本地内核时启用 `local`，通过 `MihomoHome` 实例调用 `home.profiles()`、`home.versions()` 和 `home.service()`。

### CLI 和 Homebrew

先保留 `mihomo-rs`，按[安装步骤](#安装-cli)装好 MiHound。[旧 Homebrew 配方](https://github.com/DINGDANGMAOUP/homebrew-mihomo-rs)停留在 2.2.1，`brew upgrade mihomo-rs` 不会切换到新配方。两个命令都通过 Homebrew 安装时，可用 `brew list --versions mihomo-rs mihound` 核对版本。之前用 `cargo install mihomo-rs` 安装的用户可以[从 Git 标签安装](#使用-cargo-从源码安装)。

启动前先确认数据目录、运行中的进程和下次启动的版本与配置。

```sh
mihound config path --json
mihound service status
mihound version current
mihound config current
```

1. **备份数据。** 检查输出里的 `home` 和 `path`。数据目录以 `MIHOMO_HOME` 为准。未设置时优先使用 `~/.config/mihound`，只有旧目录存在时会沿用 `~/.config/mihomo-rs`，文件不会被自动搬迁。`MIHOMO_CONFIGS_DIR` 只影响配置文件目录。
2. **选定目录。** 如果两个目录都存在，想继续使用旧目录，执行 `export MIHOMO_HOME="$HOME/.config/mihomo-rs"` 后重新检查。记得在启动项中设置同一个环境变量。
3. **接管旧服务。** 如果状态显示 `Legacy`，可先[指定控制器](#连接已有控制器)查询实时信息。用 `mihound config check` 校验已选配置，暂停会自动拉起旧命令的任务。在允许短暂中断时执行 `mihound service restart`，首次接管时不要加 `--current`。
4. **切换脚本和启动项。** 执行 `unset MIHOMO_CONTROLLER MIHOMO_SECRET` 清除临时连接设置，再用 `mihound service status` 和 `mihound service info` 确认本地服务正常。同一时间只让一个程序管理内核。等脚本和启动项都改用 `mihound` 后，再移除旧命令。

### Git 远程地址与自动下载

如果 `origin` 使用旧主仓库的 HTTPS 地址，执行 `git remote set-url origin https://github.com/DINGDANGMAOUP/mihound.git`。如果指向自己的 Fork，保留原地址。

自动下载脚本应将[旧版安装包](https://github.com/DINGDANGMAOUP/mihound/releases/tag/v2.2.1)固定到 `releases/download/v2.2.1/<原文件名>`。切换时一起更新标签（`cli-v2.3.0`）和文件名（`mihound-*`）。`sdk-v` 开头的标签对应 Rust 源码，不提供 CLI 下载。

[迁移公告](https://github.com/DINGDANGMAOUP/mihound/issues/205) · [原版 2.2.1 中文说明](https://github.com/DINGDANGMAOUP/mihound/blob/v2.2.1/README_CN.md) · [MIT 许可证](https://github.com/DINGDANGMAOUP/mihound/blob/main/LICENSE)
