# MiHound Rust SDK examples · mihomo 桌面应用示例

从仓库根目录运行。先选一种接入方式，再按需要查看对应的代码。完整集成步骤见 [English guide](../README.md#rust-sdk) 和[中文说明](../README_CN.md#rust-sdk)。

## 连接已有控制器

以下示例使用 `MihomoClient::from_env()`。填写 mihomo 的控制器地址，端口取自 `external-controller`。如果控制器需要认证，请通过密钥管理工具设置 `MIHOMO_SECRET`。

```sh
export MIHOMO_CONTROLLER=http://127.0.0.1:9090
cargo run --locked -p mihound --example 12_desktop_dashboard
```

仪表盘读取内核版本、运行模式并显示三次状态更新。其他示例可替换命令中的名称。需要位置参数时，在名称后加 `--`，例如 `--example 09_routing -- Match`。

| 示例 | 用途 | 参数 |
| --- | --- | --- |
| [05_proxy_queries](05_proxy_queries.rs) | 查看策略组和提供商，或按名称查节点 | `[NAME]` |
| [06_connection_queries](06_connection_queries.rs) | 按主机、链路和规则筛选连接 | `[HOST] [CHAIN] [RULE_TYPE] [INBOUND_TYPE] [SOURCE_IP]` |
| [07_streaming](07_streaming.rs) | 通过 WebSocket 接收日志和流量 | 无 |
| [09_routing](09_routing.rs) | 查看路由模式和前十条匹配的规则 | `[RULE_TYPE]` |
| [10_delay_progress](10_delay_progress.rs) | 逐个显示测速结果，会发起真实请求 | `GROUP [URL]` |
| [12_desktop_dashboard](12_desktop_dashboard.rs) | 在桌面页面合并连接数、内存和速率 | 无 |
| [13_select_proxy](13_select_proxy.rs) | **会切换节点**，操作后读取选择结果 | `GROUP MEMBER` |

## 管理本地内核

这些示例需要 `local`。前四个使用临时目录，无需下载内核或连接控制器。

```sh
cargo run --locked -p mihound --features local --example 01_bootstrap
```

| 示例 | 用途 | 参数 |
| --- | --- | --- |
| [01_bootstrap](01_bootstrap.rs) | 创建独立的 `MihomoHome` | 无 |
| [02_config_profiles](02_config_profiles.rs) | 保存配置并选择下次启动的配置 | 无 |
| [03_version_inventory](03_version_inventory.rs) | 查询已安装和已选的内核版本 | 无 |
| [04_service_lifecycle_dry_run](04_service_lifecycle_dry_run.rs) | 读取服务状态，不启动进程 | 无 |
| [08_complete_workflow](08_complete_workflow.rs) | 下载、启动并停止稳定版内核 | `NEW_HOME` |
| [11_bundled_kernel](11_bundled_kernel.rs) | 校验配置并启停应用自带的内核 | `HOME BINARY PROFILE [DATA_DIR]` |
| [14_reconnect](14_reconnect.rs) | 连接 CLI 托管的进程，回车重新连接，输入 `q` 退出 | 与 CLI 共用 `MIHOMO_HOME` |
| [15_profile_editor](15_profile_editor.rs) | 启动内核，检查、保存并重载配置 | `NEW_HOME BINARY` |

`08_complete_workflow` 需要访问 GitHub 下载内核。遇到 `RateLimited` 时可按提示等待，或[手动下载并校验内核](../README_CN.md#手动安装内核)，用 `11_bundled_kernel` 直接运行。准备使用空闲端口的配置，在专用目录中执行以下命令。

```sh
cargo run --locked -p mihound --features local --example 11_bundled_kernel -- ./app-data ./mihomo ./work.yaml
```

`NEW_HOME` 表示尚不存在的目录，`HOME` 表示示例专用的数据目录。Windows 下将可执行文件改为 `./mihomo.exe`。若启动后意外中断，先保留目录，用同一 `MIHOMO_HOME` 执行 `mihound service status` 核对进程。分享输出前请移除主机名、密钥、订阅地址和连接详情。
