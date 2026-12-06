use crate::game_db::GameDbEntry;
use phantom_proto::GameProfile;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use sysinfo::{ProcessesToUpdate, System};

#[derive(Debug, Clone)]
pub struct DetectedRunningGame {
    pub game_id: String,
    pub pid: u32,
    pub process_name: String,
    pub endpoints: Vec<SocketAddr>,
}

pub struct GameDetector {
    sys: System,
}

impl GameDetector {
    pub fn new() -> Self {
        Self {
            sys: System::new(),
        }
    }

    /// Scans running processes and returns `(game_id -> DetectedRunningGame)`.
    pub fn scan_running(&mut self, profiles: &[GameProfile]) -> HashMap<String, DetectedRunningGame> {
        self.sys.refresh_processes(ProcessesToUpdate::All, true);
        let mut found = HashMap::new();

        for (pid, proc_info) in self.sys.processes() {
            let proc_name = proc_info.name().to_string_lossy().to_string();
            let proc_lower = proc_name.to_lowercase();

            for game in profiles {
                if game.executables.iter().any(|exe| {
                    let e = exe.to_lowercase();
                    proc_lower == e || proc_lower.trim_end_matches(".exe") == e.trim_end_matches(".exe")
                }) {
                    let pid_u32 = pid.as_u32();
                    let endpoints = discover_pid_endpoints(pid_u32);
                    found.insert(
                        game.id.clone(),
                        DetectedRunningGame {
                            game_id: game.id.clone(),
                            pid: pid_u32,
                            process_name: proc_name.clone(),
                            endpoints,
                        },
                    );
                    break;
                }
            }
        }
        found
    }

    /// Scans Steam, Epic, and Riot installation manifests to mark installed games.
    pub fn scan_installed(&self, entries: &[GameDbEntry]) -> HashMap<String, PathBuf> {
        let mut installed = HashMap::new();
        let steam_libs = find_steam_libraries();

        for entry in entries {
            // Check Steam manifests
            if let Some(app_id) = &entry.steam_app_id {
                for lib in &steam_libs {
                    let manifest = lib.join(format!("appmanifest_{}.acf", app_id));
                    if manifest.exists() {
                        if let Some(install_dir) = parse_acf_installdir(&manifest) {
                            installed.insert(entry.id.clone(), lib.join("common").join(install_dir));
                            break;
                        }
                    }
                }
            }

            // Check Epic Games manifests
            if !installed.contains_key(&entry.id) {
                if let Some(epic_name) = &entry.epic_app_name {
                    if let Some(path) = find_epic_install(epic_name) {
                        installed.insert(entry.id.clone(), path);
                    }
                }
            }

            // Check common Windows / Riot install paths
            #[cfg(windows)]
            if !installed.contains_key(&entry.id) {
                if let Some(path) = find_windows_known_install(&entry.id) {
                    installed.insert(entry.id.clone(), path);
                }
            }
        }

        installed
    }
}

impl Default for GameDetector {
    fn default() -> Self {
        Self::new()
    }
}

fn find_steam_libraries() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let mut candidates = Vec::new();

    #[cfg(windows)]
    {
        candidates.push(PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps"));
        candidates.push(PathBuf::from(r"C:\Program Files\Steam\steamapps"));
        candidates.push(PathBuf::from(r"D:\SteamLibrary\steamapps"));
        candidates.push(PathBuf::from(r"E:\SteamLibrary\steamapps"));
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".local/share/Steam/steamapps"));
            candidates.push(home.join(".steam/steam/steamapps"));
        }
    }

    for base in candidates {
        if base.exists() {
            libs.push(base.clone());
            let vdf = base.join("libraryfolders.vdf");
            if let Ok(content) = std::fs::read_to_string(&vdf) {
                for line in content.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("\"path\"") {
                        if let Some(val) = trimmed.split('"').nth(3) {
                            let p = PathBuf::from(val.replace("\\\\", "\\")).join("steamapps");
                            if p.exists() && !libs.contains(&p) {
                                libs.push(p);
                            }
                        }
                    }
                }
            }
        }
    }
    libs
}

fn parse_acf_installdir(path: &Path) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with("\"installdir\"") {
            return t.split('"').nth(3).map(|s| s.to_string());
        }
    }
    None
}

fn find_epic_install(app_name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let manifests_dir = PathBuf::from(r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests");
    #[cfg(not(windows))]
    let manifests_dir = PathBuf::from("/nonexistent");

    let rd = std::fs::read_dir(manifests_dir).ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("item") {
            if let Ok(txt) = std::fs::read_to_string(&p) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) {
                    if val.get("AppName").and_then(|v| v.as_str()) == Some(app_name) {
                        if let Some(loc) = val.get("InstallLocation").and_then(|v| v.as_str()) {
                            return Some(PathBuf::from(loc));
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn find_windows_known_install(game_id: &str) -> Option<PathBuf> {
    let checks: &[(&str, &str)] = &[
        ("valorant", r"C:\Riot Games\VALORANT"),
        ("league-of-legends", r"C:\Riot Games\League of Legends"),
        ("minecraft", r"C:\XboxGames\Minecraft Launcher"),
        ("roblox", r"C:\Program Files (x86)\Roblox"),
    ];
    for (id, path) in checks {
        if *id == game_id && Path::new(path).exists() {
            return Some(PathBuf::from(path));
        }
    }
    None
}

/// Dynamically discovers active non-loopback remote socket endpoints owned by `pid`.
pub fn discover_pid_endpoints(pid: u32) -> Vec<SocketAddr> {
    #[cfg(target_os = "linux")]
    {
        discover_pid_endpoints_linux(pid)
    }
    #[cfg(windows)]
    {
        discover_pid_endpoints_windows(pid)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn discover_pid_endpoints_linux(pid: u32) -> Vec<SocketAddr> {
    let mut inodes = HashSet::new();
    let fd_dir = format!("/proc/{}/fd", pid);
    if let Ok(entries) = std::fs::read_dir(fd_dir) {
        for entry in entries.flatten() {
            if let Ok(target) = std::fs::read_link(entry.path()) {
                let s = target.to_string_lossy();
                if let Some(rest) = s.strip_prefix("socket:[") {
                    if let Some(inode) = rest.strip_suffix(']') {
                        inodes.insert(inode.to_string());
                    }
                }
            }
        }
    }
    if inodes.is_empty() {
        return Vec::new();
    }

    let mut endpoints = Vec::new();
    for table in ["/proc/net/udp", "/proc/net/tcp"] {
        if let Ok(content) = std::fs::read_to_string(table) {
            for line in content.lines().skip(1) {
                let cols: Vec<&str> = line.split_whitespace().collect();
                if cols.len() < 10 {
                    continue;
                }
                let inode = cols[9];
                if !inodes.contains(inode) {
                    continue;
                }
                if let Some(addr) = parse_proc_net_ipv4(cols[2]) {
                    if !addr.ip().is_unspecified() && !addr.ip().is_loopback() && addr.port() != 0 {
                        if !endpoints.contains(&addr) {
                            endpoints.push(addr);
                        }
                    }
                }
            }
        }
    }
    endpoints
}

#[cfg(target_os = "linux")]
fn parse_proc_net_ipv4(hex_addr: &str) -> Option<SocketAddr> {
    let (ip_hex, port_hex) = hex_addr.split_once(':')?;
    if ip_hex.len() != 8 {
        return None;
    }
    let ip_u32 = u32::from_str_radix(ip_hex, 16).ok()?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    // /proc/net stores IPv4 in little-endian u32 on x86_64
    let octets = ip_u32.to_le_bytes();
    Some(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::from(octets)),
        port,
    ))
}

#[cfg(windows)]
fn discover_pid_endpoints_windows(pid: u32) -> Vec<SocketAddr> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;

    let mut endpoints = Vec::new();
    unsafe {
        let mut size: u32 = 0;
        GetExtendedTcpTable(
            std::ptr::null_mut(),
            &mut size,
            0,
            AF_INET as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if size > 0 {
            let mut buf = vec![0u8; size as usize];
            if GetExtendedTcpTable(
                buf.as_mut_ptr() as *mut _,
                &mut size,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_ALL,
                0,
            ) == 0
            {
                let table = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                let rows = std::slice::from_raw_parts(
                    table.table.as_ptr(),
                    table.dwNumEntries as usize,
                );
                for row in rows {
                    if row.dwOwningPid == pid && row.dwRemoteAddr != 0 {
                        let ip = Ipv4Addr::from(u32::from_be(row.dwRemoteAddr));
                        let port = u16::from_be((row.dwRemotePort & 0xFFFF) as u16);
                        let sa = SocketAddr::new(IpAddr::V4(ip), port);
                        if !ip.is_loopback() && port != 0 && !endpoints.contains(&sa) {
                            endpoints.push(sa);
                        }
                    }
                }
            }
        }
    }
    endpoints
}
