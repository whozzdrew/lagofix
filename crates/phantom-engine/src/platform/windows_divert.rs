//! Windows WinDivert 2.2 FFI packet interception & injection bridge + Windows Registry startup.
//!
//! When running on Windows with Administrator privileges and `WinDivert.dll` + `WinDivert64.sys`
//! alongside the binary, `ActiveRedirector` dynamically loads `WinDivert.dll`, intercepts outbound
//! UDP packets matching the active game's endpoints/ports (while excluding Phantom relay nodes),
//! sends them into the encrypted Phantom tunnel, and injects decrypted replies back into the
//! Windows TCP/IP stack as inbound packets.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct PacketRedirectorStatus {
    pub driver_available: bool,
    pub active: bool,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct CapturedOutbound {
    pub remote_addr: SocketAddr,
    pub local_port: u16,
    pub payload: Vec<u8>,
}

pub fn check_redirector_capability() -> PacketRedirectorStatus {
    #[cfg(windows)]
    {
        if find_windivert_dll().is_some() {
            PacketRedirectorStatus {
                driver_available: true,
                active: false,
                detail: "WinDivert 2.2 driver detected and ready for live packet interception".into(),
            }
        } else {
            PacketRedirectorStatus {
                driver_available: false,
                active: false,
                detail: "WinDivert.dll not found alongside executable; running in socket/diagnostic mode".into(),
            }
        }
    }
    #[cfg(not(windows))]
    {
        PacketRedirectorStatus {
            driver_available: false,
            active: false,
            detail: "WinDivert kernel interception is Windows-only; running in user-space tunnel & diagnostics mode".into(),
        }
    }
}

#[cfg(windows)]
fn find_windivert_dll() -> Option<std::path::PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("WinDivert.dll");
            if p.exists() {
                return Some(p);
            }
        }
    }
    let cwd = std::path::PathBuf::from("WinDivert.dll");
    if cwd.exists() {
        return Some(cwd);
    }
    None
}

/// Parses port specification strings like `"27015-27050/udp"` or `"6015/udp"` into WinDivert clauses.
fn udp_port_spec_to_clause(spec: &str) -> Option<String> {
    let lower = spec.trim().to_lowercase();
    let port_part = lower.strip_suffix("/udp")?;
    if let Some((start_s, end_s)) = port_part.split_once('-') {
        let start: u16 = start_s.trim().parse().ok()?;
        let end: u16 = end_s.trim().parse().ok()?;
        if start <= end {
            return Some(format!("(udp.DstPort >= {} and udp.DstPort <= {})", start, end));
        }
        None
    } else {
        let port: u16 = port_part.trim().parse().ok()?;
        Some(format!("(udp.DstPort == {})", port))
    }
}

/// Builds a safe WinDivert 2.2 filter string for outbound game UDP traffic,
/// always excluding loopback and active Phantom relay nodes to prevent routing loops.
pub fn build_windivert_filter(
    endpoints: &[SocketAddr],
    port_specs: &[String],
    excluded_nodes: &[SocketAddr],
    dns_leak_prevention: bool,
) -> String {
    let mut match_clauses = Vec::new();

    for ep in endpoints.iter().take(16) {
        if let SocketAddr::V4(v4) = ep {
            match_clauses.push(format!(
                "(ip.DstAddr == {} and udp.DstPort == {})",
                v4.ip(),
                v4.port()
            ));
        }
    }

    for spec in port_specs.iter().take(16) {
        if let Some(clause) = udp_port_spec_to_clause(spec) {
            if !match_clauses.contains(&clause) {
                match_clauses.push(clause);
            }
        }
    }

    if dns_leak_prevention {
        match_clauses.push("(udp.DstPort == 53)".to_string());
    }

    if match_clauses.is_empty() {
        return "false".to_string();
    }

    let mut exclusions = vec!["not loopback".to_string()];
    for node in excluded_nodes {
        if let SocketAddr::V4(v4) = node {
            exclusions.push(format!(
                "not (ip.DstAddr == {} and udp.DstPort == {})",
                v4.ip(),
                v4.port()
            ));
        }
    }

    format!(
        "outbound and ip and udp and {} and ({})",
        exclusions.join(" and "),
        match_clauses.join(" or ")
    )
}

#[cfg(windows)]
mod win_ffi {
    use super::*;
    use crate::platform::ipv4_udp::{build_ipv4_udp, parse_ipv4_udp};
    use std::ffi::{c_char, CString};
    use tracing::{info, warn};
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    const WINDIVERT_LAYER_NETWORK: u32 = 0;
    const INVALID_HANDLE_VALUE: isize = -1;
    const OUTBOUND_FLAG_BIT: u32 = 1 << 17;

    /// Exact 80-byte WINDIVERT_ADDRESS layout for WinDivert 2.2.x.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct WinDivertAddress {
        pub timestamp: i64,
        pub flags: u32,
        pub reserved2: u32,
        pub data: [u8; 64],
    }

    impl Default for WinDivertAddress {
        fn default() -> Self {
            Self {
                timestamp: 0,
                flags: 0,
                reserved2: 0,
                data: [0u8; 64],
            }
        }
    }

    type FnOpen = unsafe extern "C" fn(*const c_char, u32, i16, u64) -> isize;
    type FnRecv =
        unsafe extern "C" fn(isize, *mut u8, u32, *mut u32, *mut WinDivertAddress) -> i32;
    type FnSend =
        unsafe extern "C" fn(isize, *const u8, u32, *mut u32, *const WinDivertAddress) -> i32;
    type FnClose = unsafe extern "C" fn(isize) -> i32;
    type FnCalcChecksums =
        unsafe extern "C" fn(*mut u8, u32, *mut WinDivertAddress, u64) -> i32;

    #[derive(Clone, Copy)]
    struct FlowContext {
        local_ip: Ipv4Addr,
        template_addr: WinDivertAddress,
    }

    pub struct ActiveRedirector {
        handle: isize,
        hmodule: *mut std::ffi::c_void,
        fn_send: FnSend,
        fn_close: FnClose,
        fn_calc_checksums: FnCalcChecksums,
        running: Arc<AtomicBool>,
        flows: Arc<Mutex<HashMap<u16, FlowContext>>>,
    }

    // SAFETY: WinDivert handle is thread-safe for concurrent Recv/Send/Close per WinDivert 2.2 docs.
    unsafe impl Send for ActiveRedirector {}
    unsafe impl Sync for ActiveRedirector {}

    impl ActiveRedirector {
        pub fn start(
            filter: &str,
        ) -> anyhow::Result<(Arc<Self>, mpsc::Receiver<CapturedOutbound>)> {
            let dll_path = find_windivert_dll()
                .ok_or_else(|| anyhow::anyhow!("WinDivert.dll not found next to phantom-cli.exe"))?;

            let wide_path: Vec<u16> = dll_path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let hmodule = unsafe { LoadLibraryW(wide_path.as_ptr()) };
            if hmodule.is_null() {
                anyhow::bail!("LoadLibraryW failed for {}", dll_path.display());
            }

            unsafe {
                let sym = |name: &[u8]| -> anyhow::Result<*const ()> {
                    let p = GetProcAddress(hmodule, name.as_ptr());
                    match p {
                        Some(func) => Ok(func as *const ()),
                        None => anyhow::bail!(
                            "Missing symbol {} in WinDivert.dll",
                            String::from_utf8_lossy(name)
                        ),
                    }
                };

                let fn_open: FnOpen = std::mem::transmute(sym(b"WinDivertOpen\0")?);
                let fn_recv: FnRecv = std::mem::transmute(sym(b"WinDivertRecv\0")?);
                let fn_send: FnSend = std::mem::transmute(sym(b"WinDivertSend\0")?);
                let fn_close: FnClose = std::mem::transmute(sym(b"WinDivertClose\0")?);
                let fn_calc_checksums: FnCalcChecksums =
                    std::mem::transmute(sym(b"WinDivertHelperCalcChecksums\0")?);

                let c_filter = CString::new(filter)?;
                let handle = fn_open(c_filter.as_ptr(), WINDIVERT_LAYER_NETWORK, 0, 0);
                if handle == INVALID_HANDLE_VALUE || handle == 0 {
                    FreeLibrary(hmodule);
                    anyhow::bail!(
                        "WinDivertOpen failed (ensure Administrator privileges & WinDivert64.sys present). Filter: {}",
                        filter
                    );
                }

                info!("WinDivert active with filter: {}", filter);

                let running = Arc::new(AtomicBool::new(true));
                let flows: Arc<Mutex<HashMap<u16, FlowContext>>> =
                    Arc::new(Mutex::new(HashMap::new()));
                let (tx, rx) = mpsc::channel::<CapturedOutbound>(1024);

                let redir = Arc::new(Self {
                    handle,
                    hmodule,
                    fn_send,
                    fn_close,
                    fn_calc_checksums,
                    running: running.clone(),
                    flows: flows.clone(),
                });

                // Dedicated blocking capture thread
                std::thread::Builder::new()
                    .name("phantom-windivert-rx".into())
                    .spawn(move || {
                        let mut buf = vec![0u8; 65535];
                        while running.load(Ordering::Relaxed) {
                            let mut recv_len: u32 = 0;
                            let mut addr = WinDivertAddress::default();
                            let ok = fn_recv(
                                handle,
                                buf.as_mut_ptr(),
                                buf.len() as u32,
                                &mut recv_len,
                                &mut addr,
                            );
                            if ok == 0 {
                                if running.load(Ordering::Relaxed) {
                                    warn!("WinDivertRecv returned error; stopping capture loop");
                                }
                                break;
                            }

                            let pkt_slice = &buf[..recv_len as usize];
                            if let Some(parsed) = parse_ipv4_udp(pkt_slice) {
                                if let Ok(mut map) = flows.lock() {
                                    map.insert(
                                        parsed.src.port(),
                                        FlowContext {
                                            local_ip: *parsed.src.ip(),
                                            template_addr: addr,
                                        },
                                    );
                                }
                                let _ = tx.try_send(CapturedOutbound {
                                    remote_addr: SocketAddr::V4(parsed.dst),
                                    local_port: parsed.src.port(),
                                    payload: parsed.payload,
                                });
                            } else {
                                // Re-inject any non-matching packet unchanged
                                let mut sent: u32 = 0;
                                fn_send(handle, pkt_slice.as_ptr(), recv_len, &mut sent, &addr);
                            }
                        }
                    })?;

                Ok((redir, rx))
            }
        }

        pub fn inject_inbound(
            &self,
            remote_addr: SocketAddr,
            local_port: u16,
            payload: &[u8],
        ) -> anyhow::Result<()> {
            if !self.running.load(Ordering::Relaxed) {
                return Ok(());
            }
            let SocketAddr::V4(remote_v4) = remote_addr else {
                return Ok(());
            };
            let ctx = {
                let map = self.flows.lock().unwrap();
                match map.get(&local_port).copied() {
                    Some(c) => c,
                    None => return Ok(()),
                }
            };

            let mut raw = build_ipv4_udp(
                *remote_v4.ip(),
                remote_v4.port(),
                ctx.local_ip,
                local_port,
                payload,
            );

            let mut addr = ctx.template_addr;
            // Flip direction to Inbound (clear Outbound bit 17)
            addr.flags &= !OUTBOUND_FLAG_BIT;

            unsafe {
                (self.fn_calc_checksums)(raw.as_mut_ptr(), raw.len() as u32, &mut addr, 0);
                let mut sent: u32 = 0;
                (self.fn_send)(self.handle, raw.as_ptr(), raw.len() as u32, &mut sent, &addr);
            }
            Ok(())
        }

        pub fn stop(&self) {
            if self.running.swap(false, Ordering::SeqCst) {
                unsafe {
                    (self.fn_close)(self.handle);
                }
            }
        }
    }

    impl Drop for ActiveRedirector {
        fn drop(&mut self) {
            self.stop();
            unsafe {
                if !self.hmodule.is_null() {
                    FreeLibrary(self.hmodule);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod win_ffi {
    use super::*;

    pub struct ActiveRedirector;

    impl ActiveRedirector {
        pub fn start(
            _filter: &str,
        ) -> anyhow::Result<(Arc<Self>, mpsc::Receiver<CapturedOutbound>)> {
            anyhow::bail!("WinDivert packet interception is only supported on Windows")
        }

        pub fn inject_inbound(
            &self,
            _remote_addr: SocketAddr,
            _local_port: u16,
            _payload: &[u8],
        ) -> anyhow::Result<()> {
            Ok(())
        }

        pub fn stop(&self) {}
    }
}

pub use win_ffi::ActiveRedirector;

#[cfg(windows)]
pub fn set_launch_on_startup(enabled: bool, exe_path: &str) -> anyhow::Result<()> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_SZ,
    };

    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let value_name: Vec<u16> = "PhantomNetwork\0".encode_utf16().collect();

    unsafe {
        let mut hkey = std::ptr::null_mut();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if status != 0 {
            anyhow::bail!("RegOpenKeyExW failed with code {}", status);
        }

        if enabled {
            let mut val_utf16: Vec<u16> = format!("\"{}\" --minimized\0", exe_path)
                .encode_utf16()
                .collect();
            let byte_len = (val_utf16.len() * 2) as u32;
            let res = RegSetValueExW(
                hkey,
                value_name.as_ptr(),
                0,
                REG_SZ,
                val_utf16.as_mut_ptr() as *const u8,
                byte_len,
            );
            RegCloseKey(hkey);
            if res != 0 {
                anyhow::bail!("RegSetValueExW failed with code {}", res);
            }
        } else {
            let _ = RegDeleteValueW(hkey, value_name.as_ptr());
            RegCloseKey(hkey);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_launch_on_startup(_enabled: bool, _exe_path: &str) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windivert_filter_matches_ports_and_excludes_relay_nodes() {
        let eps = vec!["198.51.100.10:7005".parse().unwrap()];
        let ports = vec!["7000-8500/udp".to_string(), "2099/tcp".to_string()];
        let relays = vec!["203.0.113.42:41820".parse().unwrap()];

        let filter = build_windivert_filter(&eps, &ports, &relays, true);
        assert!(filter.contains("outbound and ip and udp"));
        assert!(filter.contains("not loopback"));
        assert!(filter.contains("not (ip.DstAddr == 203.0.113.42 and udp.DstPort == 41820)"));
        assert!(filter.contains("(udp.DstPort >= 7000 and udp.DstPort <= 8500)"));
        assert!(filter.contains("(udp.DstPort == 53)"));
        assert!(!filter.contains("2099")); // TCP port ignored in UDP filter
    }
}
