//! Machine and network information via WMI (same data source as Get-NetAdapter,
//! Get-NetIPAddress, Get-NetRoute, Get-DnsClientServerAddress, Get-NetConnectionProfile).

use std::collections::HashMap;
use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use wmi::{COMLibrary, Variant, WMIConnection};

use super::wide;
use crate::model::{Machine, Nic};

type Row = HashMap<String, Variant>;

/// Owns the WMI connections. Not `Send`: create and use it on one thread.
pub struct Collector {
    std: WMIConnection,
    cim: WMIConnection,
}

impl Collector {
    pub fn new() -> Result<Self, String> {
        let com = COMLibrary::new()
            .or_else(|_| COMLibrary::without_security())
            .map_err(|e| format!("COM init: {e}"))?;
        let std = WMIConnection::with_namespace_path("ROOT\\StandardCimv2", com)
            .map_err(|e| format!("WMI StandardCimv2: {e}"))?;
        let cim = WMIConnection::new(com).map_err(|e| format!("WMI CIMV2: {e}"))?;
        Ok(Self { std, cim })
    }

    fn query(con: &WMIConnection, sql: &str) -> Vec<Row> {
        match con.raw_query::<Row>(sql) {
            Ok(rows) => rows,
            Err(e) => {
                eprintln!("[wmi] {sql}: {e}");
                Vec::new()
            }
        }
    }

    pub fn machine(&self) -> Machine {
        let os = Self::query(&self.cim, "SELECT Caption, BuildNumber FROM Win32_OperatingSystem");
        let cs = Self::query(&self.cim, "SELECT Domain, PartOfDomain, NumberOfProcessors FROM Win32_ComputerSystem");
        let os = os.first();
        let cs = cs.first();

        let caption = os.map(|r| s(r, "Caption")).unwrap_or_default();
        let caption = caption.trim().trim_start_matches("Microsoft ").to_string();
        let build_no = reg_str("CurrentBuild")
            .or_else(|| os.map(|r| s(r, "BuildNumber")))
            .unwrap_or_default();
        let build = match reg_dword("UBR") {
            Some(ubr) if !build_no.is_empty() => format!("{build_no}.{ubr}"),
            _ => build_no,
        };

        Machine {
            hostname: sysinfo::System::host_name()
                .or_else(|| std::env::var("COMPUTERNAME").ok())
                .unwrap_or_default(),
            user: std::env::var("USERNAME").unwrap_or_default(),
            domain: cs.map(|r| s(r, "Domain")).unwrap_or_default(),
            part_of_domain: cs.map(|r| b(r, "PartOfDomain")).unwrap_or(false),
            os: caption,
            os_version: reg_str("DisplayVersion").unwrap_or_default(),
            build,
            cpu: cpu_text(cs.and_then(|r| n(r, "NumberOfProcessors")).unwrap_or(1)),
            boot_ms: boot_ms(),
        }
    }

    pub fn nics(&self) -> Vec<Nic> {
        let q = |sql: &str| Self::query(&self.std, sql);

        let adapters = q("SELECT Name, InterfaceDescription, InterfaceIndex, PermanentAddress, State, \
             MediaConnectState, Speed, NdisPhysicalMedium FROM MSFT_NetAdapter \
             WHERE ConnectorPresent = TRUE OR InterfaceDescription LIKE 'Tailscale%'");

        let mut ips: HashMap<u32, Vec<String>> = HashMap::new();
        for r in q("SELECT InterfaceIndex, IPAddress, PrefixLength FROM MSFT_NetIPAddress WHERE AddressFamily = 2") {
            let ip = s(&r, "IPAddress");
            if ip.is_empty() {
                continue;
            }
            let entry = format!("{}/{}", ip, n(&r, "PrefixLength").unwrap_or(0));
            push_unique(ips.entry(idx(&r)).or_default(), entry);
        }

        let mut ipif: HashMap<u32, (Option<bool>, u64)> = HashMap::new();
        for r in q("SELECT InterfaceIndex, Dhcp, InterfaceMetric FROM MSFT_NetIPInterface WHERE AddressFamily = 2") {
            let dhcp = n(&r, "Dhcp").map(|v| v == 1);
            ipif.insert(idx(&r), (dhcp, n(&r, "InterfaceMetric").unwrap_or(0)));
        }

        // Default routes: gateways and the best (lowest) route metric per interface.
        let mut routes: HashMap<u32, (Vec<String>, u64)> = HashMap::new();
        for r in q("SELECT InterfaceIndex, NextHop, RouteMetric FROM MSFT_NetRoute WHERE DestinationPrefix = '0.0.0.0/0'") {
            let e = routes.entry(idx(&r)).or_insert((Vec::new(), u64::MAX));
            let hop = s(&r, "NextHop");
            if !hop.is_empty() && hop != "0.0.0.0" {
                push_unique(&mut e.0, hop);
            }
            e.1 = e.1.min(n(&r, "RouteMetric").unwrap_or(u64::MAX));
        }

        let mut dns: HashMap<u32, Vec<String>> = HashMap::new();
        for r in q("SELECT InterfaceIndex, ServerAddresses FROM MSFT_DNSClientServerAddress WHERE AddressFamily = 2") {
            let list = dns.entry(idx(&r)).or_default();
            for a in strs(&r, "ServerAddresses") {
                push_unique(list, a);
            }
        }

        // NetConnectivity: 4 = Internet (what the Windows network icon shows).
        let mut inet: HashMap<u32, bool> = HashMap::new();
        for r in q("SELECT InterfaceIndex, IPv4Connectivity FROM MSFT_NetConnectionProfile") {
            inet.insert(idx(&r), n(&r, "IPv4Connectivity") == Some(4));
        }

        let mut nics: Vec<Nic> = adapters
            .iter()
            .map(|r| {
                let index = idx(r);
                let enabled = n(r, "State") != Some(3); // 3 = Disabled
                let media_up = n(r, "MediaConnectState") == Some(1);
                let ipv4 = if enabled && media_up { ips.get(&index).cloned().unwrap_or_default() } else { vec![] };
                let medium = n(r, "NdisPhysicalMedium").unwrap_or(0);
                let description = s(r, "InterfaceDescription");
                let tailscale = description.starts_with("Tailscale");
                Nic {
                    index,
                    name: s(r, "Name"),
                    wifi: !tailscale && matches!(medium, 1 | 9),
                    tailscale,
                    description,
                    enabled,
                    connected: enabled && media_up && !ipv4.is_empty(),
                    internet: false,
                    mac: fmt_mac(&s(r, "PermanentAddress")),
                    ipv4,
                    gateways: if media_up { routes.get(&index).map(|r| r.0.clone()).unwrap_or_default() } else { vec![] },
                    dns: if media_up { dns.get(&index).cloned().unwrap_or_default() } else { vec![] },
                    speed_bps: if media_up { n(r, "Speed").unwrap_or(0) } else { 0 },
                    dhcp: ipif.get(&index).and_then(|v| v.0),
                }
            })
            .collect();

        // "Internet" NIC: among connected NICs that Windows says have Internet and that
        // carry a default route, the one with the lowest effective metric
        // (route metric + interface metric), i.e. the route Windows actually uses.
        let best = nics
            .iter()
            .filter(|nic| nic.connected && inet.get(&nic.index).copied().unwrap_or(false))
            .filter_map(|nic| {
                let (_, rm) = routes.get(&nic.index)?;
                let im = ipif.get(&nic.index).map(|v| v.1).unwrap_or(0);
                Some((rm.saturating_add(im), nic.index))
            })
            .min()
            .map(|(_, i)| i);
        if let Some(i) = best {
            for nic in nics.iter_mut().filter(|nic| nic.index == i) {
                nic.internet = true;
            }
        }

        nics.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        nics
    }
}

fn boot_ms() -> i64 {
    static BOOT: OnceLock<i64> = OnceLock::new();
    *BOOT.get_or_init(|| sysinfo::System::boot_time() as i64 * 1000)
}

fn idx(r: &Row) -> u32 {
    n(r, "InterfaceIndex").unwrap_or(0) as u32
}

fn n(r: &Row, k: &str) -> Option<u64> {
    match r.get(k)? {
        Variant::UI1(v) => Some(*v as u64),
        Variant::UI2(v) => Some(*v as u64),
        Variant::UI4(v) => Some(*v as u64),
        Variant::UI8(v) => Some(*v),
        Variant::I1(v) => u64::try_from(*v).ok(),
        Variant::I2(v) => u64::try_from(*v).ok(),
        Variant::I4(v) => u64::try_from(*v).ok(),
        Variant::I8(v) => u64::try_from(*v).ok(),
        Variant::Bool(v) => Some(*v as u64),
        Variant::String(v) => v.trim().parse().ok(),
        _ => None,
    }
}

fn s(r: &Row, k: &str) -> String {
    match r.get(k) {
        Some(Variant::String(v)) => v.clone(),
        _ => String::new(),
    }
}

fn b(r: &Row, k: &str) -> bool {
    matches!(r.get(k), Some(Variant::Bool(true)))
}

fn strs(r: &Row, k: &str) -> Vec<String> {
    match r.get(k) {
        Some(Variant::Array(a)) => a
            .iter()
            .filter_map(|v| if let Variant::String(x) = v { Some(x.clone()) } else { None })
            .collect(),
        Some(Variant::String(v)) => vec![v.clone()],
        _ => Vec::new(),
    }
}

fn push_unique(list: &mut Vec<String>, v: String) {
    if !list.contains(&v) {
        list.push(v);
    }
}

fn fmt_mac(raw: &str) -> String {
    let hex: String = raw.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 12 {
        return raw.to_string();
    }
    hex.as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).unwrap_or("").to_uppercase())
        .collect::<Vec<_>>()
        .join("-")
}

const CURRENT_VERSION: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";

const CPU0: &str = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";

/// Like Settings → System → About, e.g.
/// "Intel(R) Core(TM) i5-9400 CPU @ 2.90GHz (2.90 GHz) (2 processors)".
fn cpu_text(sockets: u64) -> String {
    let name = reg_str_in(CPU0, "ProcessorNameString").unwrap_or_default();
    let mut out = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(mhz) = reg_dword_in(CPU0, "~MHz").filter(|&m| m > 0) {
        out.push_str(&format!(" ({:.2} GHz)", mhz as f64 / 1000.0));
    }
    if sockets > 1 {
        out.push_str(&format!(" ({sockets} processors)"));
    }
    out.trim().to_string()
}

fn reg_str(name: &str) -> Option<String> {
    reg_str_in(CURRENT_VERSION, name)
}

fn reg_dword(name: &str) -> Option<u32> {
    reg_dword_in(CURRENT_VERSION, name)
}

fn reg_str_in(key: &str, name: &str) -> Option<String> {
    let key = wide(key);
    let val = wide(name);
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
        )
    };
    if rc != 0 {
        return None;
    }
    let chars = (len as usize / 2).saturating_sub(1);
    let s = String::from_utf16_lossy(&buf[..chars.min(buf.len())]);
    (!s.is_empty()).then_some(s)
}

fn reg_dword_in(key: &str, name: &str) -> Option<u32> {
    let key = wide(key);
    let val = wide(name);
    let mut data = 0u32;
    let mut len = 4u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut data as *mut u32 as *mut _,
            &mut len,
        )
    };
    (rc == 0).then_some(data)
}
