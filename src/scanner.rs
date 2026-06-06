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

/// Parse the system ARP table (works on macOS and Linux without sudo).
fn read_arp_table() -> HashMap<Ipv4Addr, String> {
    let mut table = HashMap::new();

    let Ok(output) = Command::new("arp").arg("-a").output() else {
        return table;
    };

    let text = String::from_utf8_lossy(&output.stdout);

    for line in text.lines() {
        // macOS: host (ip) at mac on iface ...
        // Linux: host (ip) at mac [ether] on iface ...
        let (Some(paren_open), Some(paren_close)) = (line.find('('), line.find(')')) else {
            continue;
        };

        let ip_str = &line[paren_open + 1..paren_close];

        let Ok(ip) = ip_str.parse::<Ipv4Addr>() else {
            continue;
        };

        let Some(at_pos) = line.find(" at ") else {
            continue;
        };

        let after_at = &line[at_pos + 4..];
        let mac = after_at.split_whitespace().next().unwrap_or("").to_string();

        if mac != "(incomplete)" && !mac.is_empty() {
            table.insert(ip, mac);
        }
    }

    table
}

/// Ping an IP to populate the ARP cache.
async fn ping_host(ip: Ipv4Addr) -> bool {
    let result = tokio::process::Command::new("ping")
        .args(["-c", "1", "-W", "1", &ip.to_string()])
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
