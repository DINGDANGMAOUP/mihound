use clap::{Parser, Subcommand, ValueEnum};
use mihound::core::{validate_profile_name, validate_version_name};

fn parse_profile_arg(value: &str) -> std::result::Result<String, String> {
    validate_profile_name(value)
        .map(|_| value.to_string())
        .map_err(|_| format!("Invalid profile name '{}'", value))
}

fn parse_version_arg(value: &str) -> std::result::Result<String, String> {
    validate_version_name(value)
        .map(|_| value.to_string())
        .map_err(|_| format!("Invalid version '{}'", value))
}

fn parse_install_target(value: &str) -> std::result::Result<String, String> {
    let lower = value.to_ascii_lowercase();
    if matches!(lower.as_str(), "stable" | "beta" | "nightly" | "alpha") {
        return Ok(value.to_string());
    }
    parse_version_arg(value)
}

#[derive(Parser)]
#[command(name = env!("CARGO_BIN_NAME"), version)]
#[command(about = "Manage and control mihomo proxy services", long_about = None)]
pub struct Cli {
    #[arg(short, long, global = true, help = "Enable verbose logging")]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    #[command(about = "Version management")]
    Version {
        #[command(subcommand)]
        action: VersionAction,
    },

    #[command(about = "Install mihomo kernel version", hide = true)]
    Install {
        #[arg(
            help = "Exact release tag (e.g. v1.19.35) or channel (stable/alpha/nightly/beta)",
            value_parser = parse_install_target
        )]
        version: Option<String>,
    },

    #[command(
        about = "Install and select the latest stable kernel without restarting",
        hide = true
    )]
    Update,

    #[command(about = "Set default version", hide = true)]
    Default {
        #[arg(help = "Version to set as default", value_parser = parse_version_arg)]
        version: String,
    },

    #[command(about = "List installed versions", hide = true)]
    List,

    #[command(about = "List available remote versions", hide = true)]
    ListRemote {
        #[arg(short, long, default_value = "20", help = "Number of versions to show")]
        limit: usize,
    },

    #[command(about = "Uninstall a version", hide = true)]
    Uninstall {
        #[arg(help = "Version to uninstall", value_parser = parse_version_arg)]
        version: String,
    },

    #[command(about = "Configuration profiles and paths")]
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },

    #[command(about = "Service lifecycle and telemetry")]
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },

    #[command(about = "Start mihomo service", hide = true)]
    Start,

    #[command(about = "Stop mihomo service", hide = true)]
    Stop,

    #[command(about = "Restart mihomo service", hide = true)]
    Restart,

    #[command(about = "Show service status", hide = true)]
    Status,

    #[command(about = "Proxy management")]
    Proxy {
        #[command(subcommand)]
        action: ProxyAction,
    },

    #[command(about = "Stream mihomo logs", hide = true)]
    Logs {
        #[arg(
            short,
            long,
            help = "Log level filter (info/warning/error/debug/silent)"
        )]
        level: Option<String>,
    },

    #[command(about = "Stream traffic statistics", hide = true)]
    Traffic,

    #[command(about = "Show memory usage", hide = true)]
    Memory,

    #[command(about = "Connection management")]
    Connection {
        #[command(subcommand)]
        action: ConnectionAction,
    },

    #[command(about = "Read-only environment and runtime diagnostics")]
    Doctor {
        #[command(subcommand)]
        action: DoctorAction,
    },
}

#[derive(Subcommand)]
pub enum VersionAction {
    #[command(about = "Install mihomo kernel version")]
    Install {
        #[arg(
            help = "Exact release tag (e.g. v1.19.35) or channel (stable/alpha/nightly/beta)",
            value_parser = parse_install_target
        )]
        version: Option<String>,
    },

    #[command(about = "Install and select the latest stable kernel without restarting")]
    Update,

    #[command(about = "Set default version")]
    Use {
        #[arg(help = "Version to use as default", value_parser = parse_version_arg)]
        version: String,
    },

    #[command(about = "List installed versions")]
    List,

    #[command(about = "List available remote versions")]
    ListRemote {
        #[arg(short, long, default_value = "20", help = "Number of versions to show")]
        limit: usize,
    },

    #[command(about = "Uninstall a version")]
    Uninstall {
        #[arg(help = "Version to uninstall", value_parser = parse_version_arg)]
        version: String,
    },
}

#[derive(Subcommand)]
pub enum ServiceAction {
    #[command(about = "Start mihomo service")]
    Start,

    #[command(about = "Stop mihomo service")]
    Stop,

    #[command(about = "Restart mihomo service")]
    Restart,

    #[command(about = "Show service status")]
    Status,

    #[command(about = "Stream mihomo logs")]
    Logs {
        #[arg(
            short,
            long,
            help = "Log level filter (info/warning/error/debug/silent)"
        )]
        level: Option<String>,
    },

    #[command(about = "Stream traffic statistics")]
    Traffic,

    #[command(about = "Show memory usage")]
    Memory,
}

#[derive(Subcommand)]
pub enum ConfigAction {
    #[command(about = "List config profiles")]
    List,

    #[command(about = "Show current profile and config path")]
    Current,

    #[command(about = "Show resolved config directory path")]
    Path,

    #[command(about = "Set a config option")]
    Set {
        #[arg(help = "Config key", value_enum)]
        key: ConfigKey,
        #[arg(help = "Config value")]
        value: String,
    },

    #[command(about = "Unset a config option")]
    Unset {
        #[arg(help = "Config key", value_enum)]
        key: ConfigKey,
    },

    #[command(about = "Switch to a profile")]
    Use {
        #[arg(help = "Profile name", value_parser = parse_profile_arg)]
        profile: String,
    },

    #[command(about = "Show config content")]
    Show {
        #[arg(help = "Profile name (default: current)", value_parser = parse_profile_arg)]
        profile: Option<String>,
    },

    #[command(about = "Delete a profile")]
    Delete {
        #[arg(help = "Profile name", value_parser = parse_profile_arg)]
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
            help = "Comma-separated check ids or categories to run (e.g. config.current_profile,config)"
        )]
        only: Option<Vec<String>>,
        #[arg(long, help = "Render the report as JSON")]
        json: bool,
    },

    #[command(about = "Apply safe doctor fixes")]
    Fix {
        #[arg(
            long,
            value_delimiter = ',',
            help = "Comma-separated check ids or categories to fix (e.g. config.current_yaml,config)"
        )]
        only: Option<Vec<String>>,
        #[arg(long, help = "Render the fix report as JSON")]
        json: bool,
    },

    #[command(about = "List available doctor checks")]
    List,

    #[command(about = "Explain a doctor check")]
    Explain {
        #[arg(help = "Check id")]
        check_id: String,
    },
}

#[derive(Subcommand)]
pub enum ProxyAction {
    #[command(about = "List proxy nodes")]
    List,

    #[command(about = "List proxy groups")]
    Groups,

    #[command(about = "Select a proxy for a group")]
    Switch {
        #[arg(help = "Group name")]
        group: String,
        #[arg(help = "Proxy name")]
        proxy: String,
    },

    #[command(about = "Test one proxy or all proxies")]
    Test {
        #[arg(help = "Proxy name; omit to test all proxies")]
        proxy: Option<String>,
        #[arg(short, long, default_value = "http://www.gstatic.com/generate_204")]
        url: String,
        #[arg(short, long, default_value = "5000", value_parser = clap::value_parser!(u32).range(1..=32767), help = "Measure for up to 1 to 32767 milliseconds")]
        timeout: u32,
    },

    #[command(about = "Show current proxy selection by group")]
    Current,
}

#[derive(Subcommand)]
pub enum ConnectionAction {
    #[command(about = "List active connections")]
    List {
        #[arg(long, value_parser = non_blank, help = "Filter by host name or IP")]
        host: Option<String>,
        #[arg(long, value_parser = non_blank, help = "Filter by process name")]
        process: Option<String>,
        #[arg(long, value_parser = non_blank, help = "Filter by rule")]
        rule: Option<String>,
    },

    #[command(about = "Show connection statistics")]
    Stats,

    #[command(about = "Stream connections in real-time")]
    Stream,

    #[command(about = "Close connections", group(clap::ArgGroup::new("target")
        .required(true).args(["legacy_id", "id", "all", "host", "process"])))]
    Close {
        #[arg(value_name = "ID", value_parser = parse_id)]
        legacy_id: Option<String>,
        #[arg(long, value_parser = parse_id)]
        id: Option<String>,
        #[arg(long, help = "Close all connections at execution time")]
        all: bool,
        #[arg(long, value_parser = non_blank, help = "Close by host name or IP")]
        host: Option<String>,
        #[arg(long, value_parser = non_blank, help = "Close by process name")]
        process: Option<String>,
        #[arg(
            short,
            long,
            help = "Skip confirmation prompt",
            default_value = "false"
        )]
        force: bool,
    },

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

impl ConnectionAction {
    pub fn normalize(self) -> Self {
        match self {
            Self::FilterHost { host } => Self::List {
                host: Some(host),
                process: None,
                rule: None,
            },
            Self::FilterProcess { process } => Self::List {
                host: None,
                process: Some(process),
                rule: None,
            },
            Self::CloseAll { force } => Self::Close {
                legacy_id: None,
                id: None,
                all: true,
                host: None,
                process: None,
                force,
            },
            Self::CloseByHost { host, force } => Self::Close {
                legacy_id: None,
                id: None,
                all: false,
                host: Some(host),
                process: None,
                force,
            },
            Self::CloseByProcess { process, force } => Self::Close {
                legacy_id: None,
                id: None,
                all: false,
                host: None,
                process: Some(process),
                force,
            },
            action => action,
        }
    }
}
