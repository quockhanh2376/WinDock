use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

const SOURCES: [&str; 2] = ["https://api.ipify.org", "https://checkip.amazonaws.com"];

/// Ask a public "what is my IP" service. Sends a plain GET only, no machine data.
pub fn fetch() -> Option<String> {
    let tls = native_tls::TlsConnector::new().ok()?;
    let agent = ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout(Duration::from_secs(8))
        .user_agent("WinDock")
        .build();
    for url in SOURCES {
        let Ok(resp) = agent.get(url).call() else { continue };
        let Ok(body) = resp.into_string() else { continue };
        let ip = body.trim();
        if ip.parse::<IpAddr>().is_ok() {
            return Some(ip.to_string());
        }
    }
    None
}
