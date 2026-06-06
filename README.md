# netfind

A fast, interactive LAN host discovery tool written in Rust: for Mac, Linux and Windows. (Windows version currently untested... PR if you have issues!)

No sudo required!

Pick a network interface, scan the subnet, and get a filterable list of hosts with IP addresses, MAC addresses, and hostnames.

Download the latest release from the [releases page](https://github.com/sjmeverett/netfind/releases).

<p align="center">
  <img src="assets/interface-selection.svg" alt="Interface selection" width="620">
</p>
<p align="center">
  <img src="assets/scan-results.svg" alt="Scan results with filtering" width="720">
</p>

## Features

- **No sudo**: uses ping + ARP cache instead of raw sockets
- **Interactive filter**: press `f` and type to filter by IP, MAC, or hostname
- **Clipboard copy**: press `enter` to copy the selected IP (auto-detects `pbcopy`, `xclip`, `xsel`, `wl-copy`)
- **Interface selector**: choose which network interface to scan
- **Live progress**: see hosts appear as the scan runs
- **Rescan**: press `r` to re-scan without restarting

## Install

```
cargo install --path .
```

Or build from source:

```
cargo build --release
./target/release/netfind
```

## Usage

Run `netfind`, select an interface, and you're scanning.

### Keybindings

| Key | Action |
|-----|--------|
| `f` | Enter filter mode |
| `Esc` | Exit filter mode / quit |
| `q` | Quit (normal mode) |
| `r` | Rescan (normal mode) |
| `i` | Back to interface selection |
| `Enter` | Copy selected IP to clipboard |
| `Up/Down` | Navigate host list |

## How it works

1. Lists non-loopback network interfaces via `pnet_datalink`
2. Ping-sweeps the subnet (64 concurrent pings via tokio)
3. Reads the system ARP table (`arp -a`) for MAC addresses
4. Does reverse DNS lookups for hostnames
5. Displays results in an interactive TUI (`ratatui`)

## License

ISC
