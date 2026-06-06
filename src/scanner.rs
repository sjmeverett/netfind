use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use dns_lookup::lookup_addr;
use ipnetwork::Ipv4Network;
use tokio::sync::Mutex;
use tokio::time::timeout;

#[derive(Clone, Debug)]
pub struct Host {
    pub ip: Ipv4Addr,
    pub mac: String,
    pub hostname: String,
}

/// List network interfaces with IPv4 addresses and subnets.
pub fn list_interfaces() -> Vec<(String, Ipv4Network)> {
    let mut interfaces = Vec::new();

    for iface in pnet_datalink::interfaces() {
        for addr in &iface.ips {
            if let IpAddr::V4(ipv4) = addr.ip() {
                if ipv4.is_loopback() {
                    continue;
                }

                if let Ok(network) = Ipv4Network::new(ipv4, addr.prefix()) {
                    interfaces.push((iface.name.clone(), network));
                }
            }
        }
    }

    interfaces
}

/// Parse the system ARP table (works on macOS, Linux, and Windows without sudo).
fn read_arp_table() -> HashMap<Ipv4Addr, String> {
    let mut table = HashMap::new();

    let Ok(output) = Command::new("arp").arg("-a").output() else {
        return table;
    };

    let text = String::from_utf8_lossy(&output.stdout);

    for line in text.lines() {
        if let Some((ip, mac)) = parse_arp_line(line) {
            table.insert(ip, mac);
        }
    }

    table
}

/// Parse a single line of ARP output into (ip, mac) if valid.
#[cfg(not(target_os = "windows"))]
fn parse_arp_line(line: &str) -> Option<(Ipv4Addr, String)> {
    // macOS: host (ip) at mac on iface ...
    // Linux: host (ip) at mac [ether] on iface ...
    let paren_open = line.find('(')?;
    let paren_close = line.find(')')?;
    let ip: Ipv4Addr = line[paren_open + 1..paren_close].parse().ok()?;

    let at_pos = line.find(" at ")?;
    let after_at = &line[at_pos + 4..];
    let mac = after_at.split_whitespace().next().unwrap_or("");

    if mac == "(incomplete)" || mac.is_empty() {
        return None;
    }

    Some((ip, mac.to_string()))
}

/// Parse a single line of ARP output into (ip, mac) if valid.
#[cfg(target_os = "windows")]
fn parse_arp_line(line: &str) -> Option<(Ipv4Addr, String)> {
    // Windows: "  192.168.1.1          aa-bb-cc-dd-ee-ff     dynamic"
    let trimmed = line.trim();
    let mut parts = trimmed.split_whitespace();

    let ip: Ipv4Addr = parts.next()?.parse().ok()?;
    let mac = parts.next()?;

    // Skip header lines and incomplete entries
    if mac.contains("---") || mac == "ff-ff-ff-ff-ff-ff" {
        return None;
    }

    // Normalize Windows mac format (aa-bb-cc-dd-ee-ff -> aa:bb:cc:dd:ee:ff)
    let mac = mac.replace('-', ":");
    Some((ip, mac))
}

/// Ping an IP to populate the ARP cache.
async fn ping_host(ip: Ipv4Addr) -> bool {
    let ip_str = ip.to_string();

    let args: &[&str] = if cfg!(target_os = "windows") {
        &["-n", "1", "-w", "1000", &ip_str]
    } else {
        &["-c", "1", "-W", "1", &ip_str]
    };

    let result = tokio::process::Command::new("ping")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await;

    matches!(result, Ok(status) if status.success())
}

/// Reverse DNS lookup for a hostname.
fn resolve_hostname(ip: Ipv4Addr) -> String {
    match lookup_addr(&IpAddr::V4(ip)) {
        Ok(name) => {
            if name == ip.to_string() {
                String::new()
            } else {
                name
            }
        }
        Err(_) => String::new(),
    }
}

/// Scan a subnet by ping-sweeping, then reading ARP and DNS.
pub async fn scan_subnet(
    network: Ipv4Network,
    hosts: Arc<Mutex<Vec<Host>>>,
    progress: Arc<Mutex<(u32, u32)>>,
) {
    let ips: Vec<Ipv4Addr> = network.iter().collect();
    let total = ips.len() as u32;

    {
        let mut progress = progress.lock().await;
        progress.1 = total;
    }

    let batch_size = 64;

    for chunk in ips.chunks(batch_size) {
        let mut tasks = Vec::new();

        for &ip in chunk {
            tasks.push(tokio::spawn(async move {
                let alive = timeout(Duration::from_secs(2), ping_host(ip))
                    .await
                    .unwrap_or(false);
                (ip, alive)
            }));
        }

        for task in tasks {
            if let Ok((ip, alive)) = task.await {
                {
                    let mut progress = progress.lock().await;
                    progress.0 += 1;
                }

                if alive {
                    let hostname = resolve_hostname(ip);
                    let mut hosts = hosts.lock().await;
                    hosts.push(Host {
                        ip,
                        mac: String::new(),
                        hostname,
                    });
                }
            }
        }
    }

    // Read ARP table to fill in MACs
    let arp_table = read_arp_table();
    let mut hosts = hosts.lock().await;

    for host in hosts.iter_mut() {
        if let Some(mac) = arp_table.get(&host.ip) {
            host.mac = mac.clone();
        }
    }

    hosts.sort_by_key(|host| host.ip);
}
