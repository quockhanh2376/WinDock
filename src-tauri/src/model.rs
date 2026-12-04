use serde::Serialize;

/// Static-ish information about this computer.
#[derive(Serialize, Clone, PartialEq, Default, Debug)]
pub struct Machine {
    pub hostname: String,
    pub user: String,
    /// Domain or workgroup name.
    pub domain: String,
    pub part_of_domain: bool,
    /// e.g. "Windows 11 IoT Enterprise LTSC"
    pub os: String,
    /// e.g. "24H2"
    pub os_version: String,
    /// e.g. "26100.2314"
    pub build: String,
    /// e.g. "Intel(R) Core(TM) i5-9400 CPU @ 2.90GHz (2.90 GHz) (2 processors)"
    pub cpu: String,
    /// Boot time, Unix epoch milliseconds.
    pub boot_ms: i64,
}

/// One physical network adapter (or the Tailscale tunnel, if installed).
#[derive(Serialize, Clone, PartialEq, Debug)]
pub struct Nic {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub wifi: bool,
    /// Tailscale virtual adapter (shown even though it is not physical).
    pub tailscale: bool,
    /// Adapter is enabled (not "Disabled" in Network Connections).
    pub enabled: bool,
    /// Media connected and has at least one IPv4 address.
    pub connected: bool,
    /// Carries the preferred default route and Windows reports Internet access.
    pub internet: bool,
    pub mac: String,
    /// "192.168.1.20/24"
    pub ipv4: Vec<String>,
    pub gateways: Vec<String>,
    pub dns: Vec<String>,
    pub speed_bps: u64,
    pub dhcp: Option<bool>,
}

#[derive(Serialize, Clone)]
pub struct Stats {
    pub cpu: f32,
    pub ram_used: u64,
    pub ram_total: u64,
}
