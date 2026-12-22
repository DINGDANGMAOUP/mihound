use clap::{Args, Parser, Subcommand, ValueEnum};
use std::num::NonZeroUsize;

#[derive(Parser)]
#[command(name = env!("CARGO_BIN_NAME"), version)]
#[command(
    about = "MiHound manages local mihomo kernels and controls running services",
    after_help = "Upgrading from mihomo-rs? Check your existing installation before starting a kernel.
  mihound config path --json
  mihound service status

First local start (downloads the stable kernel)
  mihound version update
  mihound service start
  mihound service info

Existing controller
  mihound --controller http://127.0.0.1:9090 service info
  mihound --controller https://controller.example.org --secret-env OFFICE_TOKEN proxy groups

Live commands use --controller, then MIHOMO_CONTROLLER, then the managed service.
Use 'mihound <COMMAND> --help' to see actions."
)]
pub struct Cli {
    #[arg(
        short,
        long,
        global = true,
        help = "Show the CLI version and detailed error causes"
    )]
    pub verbose: bool,

    #[arg(
        long,
        global = true,
        help = "JSON or JSON Lines for streams (except config show)"
    )]
    pub json: bool,

    #[command(flatten)]
    pub target: crate::target::ControllerOptions,

    #[command(subcommand)]
    pub command: RootCommand,
}

// Keep the mihomo-rs top-level spellings without duplicating every flag and
// help string. Only the canonical groups appear in the root help.
#[derive(Subcommand)]
#[command(mut_subcommands(hide_legacy))]
pub enum RootCommand {
    #[command(flatten)]
    Group(Commands),
    #[command(flatten)]
    Version(VersionAction),
    #[command(flatten)]
    Service(ServiceAction),
}

fn hide_legacy(cmd: clap::Command) -> clap::Command {
    let name = cmd.get_name();
    if name == "use" {
        cmd.alias("default")
            .override_usage("mihound default [OPTIONS] <VERSION>")
            .hide(true)
    } else if VersionAction::has_subcommand(name) || ServiceAction::has_subcommand(name) {
        cmd.hide(true)
    } else {
        cmd
    }
}

impl RootCommand {
    pub fn normalize(self) -> Commands {
        match self {
            Self::Version(action) => Commands::Version { action },
            Self::Service(action) => Commands::Service { action },
            Self::Group(command) => command,
        }
    }
}

#[derive(Subcommand)]
pub enum Commands {
    #[command(
        about = "Install and select local kernels",
        after_help = "Use 'version update' to install and select stable. 'version install' only downloads.
Use '--version' for this CLI, 'version current' for the next start and 'service info' for the running kernel."
    )]
    Version {
        #[command(subcommand)]
        action: VersionAction,
    },

    #[command(
        about = "Import, check and select local YAML profiles",
        after_help = "Use a profile name without .yaml. With a kernel selected, run
  mihound config import work ./work.yaml
  mihound config check work
  mihound config use work

Start or restart to apply the selection. Use 'config path' to locate the stored files."
    )]
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },

    #[command(
        about = "Start or stop a local service and inspect live settings",
        after_help = "Local only      start, stop, restart, status
Live controller info, mode, set, reload, logs, traffic, memory

Use 'service restart' for the next selection or 'service restart --current' for the running binary and source.
'service reload' applies the current source, or the kernel's original file on an explicit controller."
    )]
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },

    #[command(
        about = "Find groups, switch proxies and measure latency",
        after_help = "Use 'proxy groups' to find a group, then 'proxy list --group <GROUP>' for member health.
'proxy test <GROUP>' measures its current route. 'proxy test --group <GROUP>' measures members.
An HTTP response can have a latency even when the group's expected status check fails."
    )]
    Proxy {
        #[command(subcommand)]
        action: ProxyAction,
    },

    #[command(about = "Inspect live rules and hit counts or refresh a rule provider")]
    Rule {
        #[command(subcommand)]
        action: RuleAction,
    },

    #[command(
        about = "Inspect, stream and close live connections",
        after_help = "Preview the filters before closing. Listing and closing each take a fresh snapshot.
  mihound connection list --host example.org --rule-type Domain
  mihound connection close --host example.org --rule-type Domain
  mihound connection list --source-ip 127.0.0.1 --inbound-type Socks5

List, stream and close share filters. --chain and --provider must match the same hop.
Use --rule-payload for an exact rule set name or --id to close a single connection."
    )]
    Connection {
        #[command(subcommand)]
        action: ConnectionCommand,
    },

    #[command(
        about = "Diagnose local settings or an explicit controller",
        after_help = "'doctor run' checks the local installation, even when MIHOMO_CONTROLLER is set.
Use '--controller <URL> doctor run' to check only that endpoint. 'doctor fix' changes local files."
    )]
    Doctor {
        #[command(subcommand)]
        action: DoctorAction,
    },
}

#[derive(Subcommand)]
pub enum VersionAction {
    #[command(about = "Install a build without selecting it (default: stable)")]
    Install {
        #[arg(help = "Exact release tag (e.g. v1.19.35) or channel (stable/alpha/nightly/beta)")]
        version: Option<String>,
    },

    #[command(about = "Install and select the latest stable kernel without restarting")]
    Update,

    #[command(about = "Select an installed kernel for the next start")]
    Use {
        #[arg(help = "Version to set as default")]
        version: String,
    },

    #[command(about = "Show the kernel selected for the next start")]
    Current,

    #[command(about = "List installed versions (* marks the next start)")]
    List,

    #[command(about = "List available remote versions")]
    ListRemote {
        #[arg(
            short,
            long,
            default_value = "20",
            help = "Maximum number of releases to show"
        )]
        limit: NonZeroUsize,
    },

    #[command(about = "Uninstall a version")]
    Uninstall {
        #[arg(help = "Version to uninstall")]
        version: String,
    },
}

#[derive(Args)]
pub struct StreamOptions {
    #[arg(long, help = "Stop after this many events (default: until Ctrl+C)")]
    pub count: Option<NonZeroUsize>,
}

#[derive(Subcommand)]
pub enum ServiceAction {
    #[command(about = "Start the selected local kernel and profile")]
    Start,

    #[command(about = "Stop the managed local process")]
    Stop,

    #[command(about = "Restart with the next selection or the current run's files")]
    Restart {
        #[arg(
            long,
            help = "Keep the running binary and data directory, and re-read its profile"
        )]
        current: bool,
    },

    #[command(about = "Show the local process record without contacting the API")]
    Status,

    #[command(about = "Read live kernel settings, TUN status and proxy ports")]
    Info,

    #[command(about = "Read the live routing mode or change it and verify the result")]
    Mode {
        #[arg(help = "rule, global or direct. Omit to print the current mode")]
        mode: Option<mihound::RoutingMode>,
    },

    #[command(
        about = "Change live settings and read them back without editing YAML",
        after_help = "With --json, applied is true for a match, false for a differing or missing value,
and null if the read failed. Inspect 'service info' before repeating a change.",
        group(clap::ArgGroup::new("setting").required(true).multiple(true)
            .args(["mode", "log_level", "ipv6", "sniffing", "tcp_concurrent"]))
    )]
    Set {
        #[arg(long, help = "rule, global or direct")]
        mode: Option<mihound::RoutingMode>,
        #[arg(long, help = "debug, info, warning, error or silent")]
        log_level: Option<mihound::LogLevel>,
        #[arg(
            long,
            help = "Change IPv6 resolution in the kernel. This cannot enable IPv6 on a remote proxy"
        )]
        ipv6: Option<bool>,
        #[arg(long, help = "Enable or disable the profile's configured sniffer")]
        sniffing: Option<bool>,
        #[arg(long, help = "Enable or disable concurrent TCP connection attempts")]
        tcp_concurrent: Option<bool>,
    },

    #[command(
        about = "Apply the managed source or reload the explicit controller's original file"
    )]
    Reload,

    #[command(about = "Stream mihomo logs")]
    Logs {
        #[arg(
            short,
            long,
            help = "Minimum log level (debug, info, warning, error or silent)"
        )]
        level: Option<mihound::LogLevel>,
        #[command(flatten)]
        stream: StreamOptions,
    },

    #[command(about = "Stream traffic statistics")]
    Traffic(StreamOptions),

    #[command(about = "Read memory once or stream with --watch or --count")]
    Memory {
        #[arg(long, help = "Keep sampling until Ctrl+C")]
        watch: bool,
        #[arg(long, help = "Read this many samples, then exit (implies --watch)")]
        count: Option<NonZeroUsize>,
    },
}

#[derive(Subcommand)]
pub enum ConfigAction {
    #[command(
        about = "Import a local YAML file or stdin without selecting it",
        after_help = "For subscriptions, download the YAML with a trusted client first.
  mihound config import work ./work.yaml
  mihound config import work < ./work.yaml
Keep the subscription URL and token out of command arguments."
    )]
    Import {
        #[arg(help = "Profile name, e.g. work without .yaml or .yml")]
        profile: String,
        #[arg(
            value_name = "FILE",
            default_value = "-",
            help = "Local YAML file, or - to read stdin"
        )]
        file: std::path::PathBuf,
        #[arg(short, long, help = "Replace the existing profile")]
        force: bool,
    },

    #[command(about = "Validate a profile, local file or stdin with mihomo -t")]
    Check {
        #[arg(help = "Profile name, defaults to the next selection")]
        profile: Option<String>,
        #[arg(
            long,
            conflicts_with = "profile",
            help = "Check a YAML file without importing it. Use - to read stdin"
        )]
        file: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Use this trusted mihomo executable instead of the selected version"
        )]
        binary: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Resolve resources here (defaults to the file's directory or the working directory for stdin)"
        )]
        data_dir: Option<std::path::PathBuf>,
        #[arg(
            long,
            help = "Print validation details to stderr. May reveal credentials"
        )]
        details: bool,
    },

    #[command(about = "List profiles (* marks the next start)")]
    List,

    #[command(about = "Show the profile selected for the next start and its path")]
    Current,

    #[command(
        about = "Show the profile directory. Use --json for its source and the active Home",
        after_help = "Profiles use MIHOMO_CONFIGS_DIR, then the saved configs-dir, then <home>/configs.
MIHOMO_HOME overrides the default ~/.config/mihound. Use an absolute path for scripts.
Only profile directories expand a leading ~ inside MiHound.
MiHound reuses ~/.config/mihomo-rs if ~/.config/mihound is absent. No files are moved.
When both exist, even an empty ~/.config/mihound takes priority. To use the old Home, run
  export MIHOMO_HOME=\"$HOME/.config/mihomo-rs\"
In JSON, home contains the kernel and service records. path and source describe the profile directory."
    )]
    Path,

    #[command(about = "Set the profile directory without moving files")]
    Set {
        #[arg(help = "Config key", value_enum)]
        key: ConfigKey,
        #[arg(
            help = "Absolute path or path relative to MIHOMO_HOME",
            value_name = "PATH"
        )]
        value: String,
    },

    #[command(about = "Clear the saved profile directory without moving files")]
    Unset {
        #[arg(help = "Config key", value_enum)]
        key: ConfigKey,
    },

    #[command(about = "Select an existing profile for the next start")]
    Use {
        #[arg(help = "Profile name without .yaml")]
        profile: String,
    },

    #[command(about = "Print raw YAML, including credentials (no --json)")]
    Show {
        #[arg(help = "Profile name without .yaml (default: next selection)")]
        profile: Option<String>,
    },

    #[command(about = "Delete a profile")]
    Delete {
        #[arg(help = "Profile name without .yaml")]
        profile: String,
    },
}

#[derive(Clone, Debug, ValueEnum, PartialEq, Eq)]
pub enum ConfigKey {
    ConfigsDir,
}

#[derive(Subcommand)]
pub enum DoctorAction {
    #[command(about = "Run doctor checks")]
    Run {
        #[arg(
            long,
            value_delimiter = ',',
            value_parser = parse_check,
            help = "Comma-separated check ids or categories to run (e.g. config.current_profile,config)"
        )]
        only: Option<Vec<String>>,
    },

    #[command(about = "Apply safe doctor fixes")]
    Fix {
        #[arg(
            long,
            value_delimiter = ',',
            value_parser = parse_check,
            help = "Comma-separated check ids or categories to fix (e.g. config.current_yaml,config)"
        )]
        only: Option<Vec<String>>,
    },

    #[command(about = "List available doctor checks")]
    List,

    #[command(about = "Explain a doctor check")]
    Explain {
        #[arg(help = "Check id")]
        check_id: String,
    },
}

#[derive(Args)]
pub struct ProxySource {
    #[arg(long, value_parser = non_blank, conflicts_with = "global", help = "Use this provider's nodes")]
    pub provider: Option<String>,
    #[arg(long, help = "Only use the global proxy table")]
    pub global: bool,
}

#[derive(Subcommand)]
pub enum ProxyAction {
    #[command(about = "List nodes or the ordered members of a group with their source and health")]
    List {
        #[command(flatten)]
        source: ProxySource,
        #[arg(long, conflicts_with_all = ["provider", "global"], value_parser = non_blank,
            help = "Show all members and their health for this group's probe URL")]
        group: Option<String>,
    },

    #[command(about = "List proxy providers, node counts and reported subscription usage")]
    Providers,

    #[command(about = "Refresh a proxy provider from its configured source")]
    UpdateProvider {
        #[arg(value_parser = non_blank)]
        provider: String,
    },

    #[command(about = "Run a provider's configured health check")]
    CheckProvider {
        #[arg(value_parser = non_blank)]
        provider: String,
    },

    #[command(about = "List proxy groups")]
    Groups,

    #[command(about = "Show one node or the members of a group in selection order")]
    Show {
        #[arg(value_parser = non_blank)]
        name: String,
        #[command(flatten)]
        source: ProxySource,
    },

    #[command(about = "Resume automatic selection in a pinned group")]
    Reset {
        #[arg(value_parser = non_blank, help = "Automatic group such as Fallback or URLTest")]
        group: String,
    },

    #[command(about = "Select a proxy for a group")]
    Switch {
        #[arg(value_parser = non_blank, help = "Group name")]
        group: String,
        #[arg(value_parser = non_blank, help = "Proxy name")]
        proxy: String,
    },

    #[command(
        about = "Measure latency for a node, group members or all eligible nodes",
        after_help = "Probes use the selected route directly and bypass inbound rules.
To compare IPv4 and IPv6, repeat with the same node and a trusted --url for each family.
IPv6 addresses in URLs need brackets. For rule hits, send traffic through the proxy port."
    )]
    Test {
        #[arg(value_parser = non_blank, help = "Measure one node or group")]
        proxy: Option<String>,
        #[arg(
            long,
            conflicts_with_all = ["proxy", "provider", "global"],
            value_parser = non_blank,
            help = "Measure direct members without clearing a manual pin"
        )]
        group: Option<String>,
        #[command(flatten)]
        source: ProxySource,
        #[arg(
            short,
            long,
            help = "HTTP(S) target. Defaults to the group or provider probe URL if set, otherwise http://www.gstatic.com/generate_204"
        )]
        url: Option<String>,
        #[arg(
            short, long,
            default_value = "5000",
            value_parser = clap::value_parser!(u32).range(1..=32767),
            help = "Kernel timeout in milliseconds (1-32767)"
        )]
        timeout: u32,
    },

    #[command(about = "Show current proxy selection by group")]
    Current,
}

#[derive(Subcommand)]
pub enum RuleAction {
    #[command(about = "List loaded rule sets with their size and last update")]
    Providers,

    #[command(about = "Refresh a rule set from its configured source")]
    UpdateProvider {
        #[arg(value_parser = non_blank)]
        provider: String,
    },

    #[command(
        about = "List live rules in evaluation order, matching every supplied filter",
        after_help = "Hits count routing decisions. A connection can still fail after matching a rule."
    )]
    List {
        #[arg(long = "type", value_name = "TYPE", value_parser = non_blank, help = "Profile or controller type, ignoring case (DOMAIN-SUFFIX or DomainSuffix). IP-CIDR selects IPv4, IP-CIDR6 IPv6, IPCIDR both")]
        rule_type: Option<String>,
        #[arg(long, value_parser = non_blank, help = "Pattern or rule set name contains this text")]
        payload: Option<String>,
        #[arg(long, value_parser = non_blank, help = "Exact target proxy, group or built-in action")]
        proxy: Option<String>,
        #[arg(long, help = "Show at most this many rules after filtering")]
        limit: Option<NonZeroUsize>,
    },
}

#[derive(Args, Default, PartialEq)]
#[group(id = "filters", multiple = true)]
pub struct ConnectionFilters {
    #[arg(long, value_parser = non_blank, help = "Exact IP (IPv6 brackets optional) or case-sensitive host/address substring")]
    host: Option<String>,
    #[arg(long, help = "Exact client IPv4 or IPv6 address")]
    source_ip: Option<std::net::IpAddr>,
    #[arg(long, value_parser = non_blank, help = "Complete inbound type, ignoring case (e.g. HTTPS or Socks5)")]
    inbound_type: Option<String>,
    #[arg(long, value_parser = non_blank, help = "Process name or path contains this text")]
    process: Option<String>,
    #[arg(long, visible_alias = "rule", value_parser = non_blank, help = "Complete rule type, ignoring case (e.g. Domain or DOMAIN-SUFFIX)")]
    rule_type: Option<String>,
    #[arg(long, conflicts_with = "rule_type", value_parser = non_blank, help = "Case-sensitive substring of a rule name (e.g. Domain also matches DomainSuffix)")]
    rule_contains: Option<String>,
    #[arg(long, value_parser = non_blank, help = "Exact matched rule payload, e.g. a RULE-SET name")]
    rule_payload: Option<String>,
    #[arg(long, value_parser = non_blank, help = "Exact node, group or action name in the live chain (case-sensitive)")]
    chain: Option<String>,
    #[arg(long, value_parser = non_blank, help = "Exact provider name, on the same hop as --chain when both are set")]
    provider: Option<String>,
}

impl ConnectionFilters {
    pub fn as_filter(&self) -> mihound::ConnectionFilter<'_> {
        mihound::ConnectionFilter {
            host: self.host.as_deref(),
            source_ip: self.source_ip,
            connection_type: self.inbound_type.as_deref(),
            process: self.process.as_deref(),
            rule: self
                .rule_type
                .as_deref()
                .map(mihound::RuleMatch::Type)
                .or_else(|| {
                    self.rule_contains
                        .as_deref()
                        .map(mihound::RuleMatch::Contains)
                }),
            rule_payload: self.rule_payload.as_deref(),
            chain: self.chain.as_deref(),
            provider: self.provider.as_deref(),
        }
    }
}

#[derive(Subcommand)]
pub enum ConnectionAction {
    #[command(about = "List active connections matching every supplied filter")]
    List(ConnectionFilters),

    #[command(about = "Show connection statistics")]
    Stats,

    #[command(
        about = "Stream matching connections with service-wide totals (top three in text, all matches in JSON)"
    )]
    Stream {
        #[command(flatten)]
        filters: ConnectionFilters,
        #[arg(long, value_name = "MS", value_parser = clap::value_parser!(u32).range(1..=2147483647), help = "Refresh interval in milliseconds (default: kernel setting)")]
        interval: Option<u32>,
        #[command(flatten)]
        stream: StreamOptions,
    },

    #[command(
        about = "Close one ID, the intersection of filters, or all live connections",
        override_usage = "mihound connection close [OPTIONS] --id <ID>
       mihound connection close [OPTIONS] <FILTERS>...
       mihound connection close [OPTIONS] --all",
        after_help = "Preview the same filters with 'connection list'. Closing takes a fresh snapshot.
  mihound connection list --chain Tokyo --provider Office
  mihound connection close --chain Tokyo --provider Office",
        group(clap::ArgGroup::new("single").args(["legacy_id", "id", "all"])
            .conflicts_with("filters"))
    )]
    Close {
        #[arg(value_name = "ID", value_parser = parse_id, hide = true)]
        legacy_id: Option<String>,
        #[arg(long, value_parser = parse_id, help = "One full connection ID (no prompt)")]
        id: Option<String>,
        #[arg(long, help = "Close all connections at execution time")]
        all: bool,
        #[command(flatten)]
        filters: ConnectionFilters,
        #[arg(
            short,
            long,
            help = "Confirm a batch without a prompt (required with --json or non-interactive input)"
        )]
        force: bool,
    },
}

#[derive(Subcommand)]
pub enum ConnectionCommand {
    #[command(flatten)]
    Standard(Box<ConnectionAction>),

    #[command(about = "Close all connections", hide = true)]
    CloseAll {
        #[arg(
            short,
            long,
            help = "Skip confirmation prompt",
            default_value = "false"
        )]
        force: bool,
    },

    #[command(about = "Filter connections by host", hide = true)]
    FilterHost {
        #[arg(value_parser = non_blank, help = "Host name or IP to filter")]
        host: String,
    },

    #[command(about = "Filter connections by process", hide = true)]
    FilterProcess {
        #[arg(value_parser = non_blank, help = "Process name to filter")]
        process: String,
    },

    #[command(about = "Close connections by host", hide = true)]
    CloseByHost {
        #[arg(value_parser = non_blank, help = "Host name or IP")]
        host: String,
        #[arg(
            short,
            long,
            help = "Skip confirmation prompt",
            default_value = "false"
        )]
        force: bool,
    },

    #[command(about = "Close connections by process", hide = true)]
    CloseByProcess {
        #[arg(value_parser = non_blank, help = "Process name")]
        process: String,
        #[arg(
            short,
            long,
            help = "Skip confirmation prompt",
            default_value = "false"
        )]
        force: bool,
    },
}

fn parse_check(value: &str) -> Result<String, String> {
    non_blank(value.trim())
}

fn non_blank(value: &str) -> Result<String, String> {
    if value.trim().is_empty() {
        return Err("A non-empty value is required".into());
    }
    Ok(value.to_owned())
}

fn parse_id(value: &str) -> Result<String, String> {
    if matches!(value, "." | "..") {
        return Err("Invalid connection ID".into());
    }
    non_blank(value)
}

impl ConnectionCommand {
    pub fn normalize(self) -> ConnectionAction {
        match self {
            Self::FilterHost { host } => ConnectionAction::List(ConnectionFilters {
                host: Some(host),
                ..Default::default()
            }),
            Self::FilterProcess { process } => ConnectionAction::List(ConnectionFilters {
                process: Some(process),
                ..Default::default()
            }),
            Self::CloseAll { force } => ConnectionAction::Close {
                legacy_id: None,
                id: None,
                all: true,
                filters: ConnectionFilters::default(),
                force,
            },
            Self::CloseByHost { host, force } => ConnectionAction::Close {
                legacy_id: None,
                id: None,
                all: false,
                filters: ConnectionFilters {
                    host: Some(host),
                    ..Default::default()
                },
                force,
            },
            Self::CloseByProcess { process, force } => ConnectionAction::Close {
                legacy_id: None,
                id: None,
                all: false,
                filters: ConnectionFilters {
                    process: Some(process),
                    ..Default::default()
                },
                force,
            },
            Self::Standard(action) => *action,
        }
    }
}

impl Commands {
    pub fn supports_controller(&self) -> bool {
        matches!(
            self,
            Self::Proxy { .. }
                | Self::Rule { .. }
                | Self::Connection { .. }
                | Self::Service {
                    action: ServiceAction::Info
                        | ServiceAction::Mode { .. }
                        | ServiceAction::Set { .. }
                        | ServiceAction::Reload
                        | ServiceAction::Logs { .. }
                        | ServiceAction::Traffic(_)
                        | ServiceAction::Memory { .. }
                }
                | Self::Doctor {
                    action: DoctorAction::Run { .. }
                }
        )
    }
}
