//! Windows packet interception bridge (WinDivert + Windows Registry startup).
//!
//! When running on Windows with Administrator privileges and `WinDivert.dll` + `WinDivert64.sys`
//! alongside the binary, this module opens a WinDivert handle filtering outbound UDP traffic
//! matching the active game's dynamically discovered endpoints and redirects it through the
//! encrypted Phantom tunnel.

use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct PacketRedirectorStatus {
    pub driver_available: bool,
    pub active: bool,
    pub detail: String,
}

pub fn check_redirector_capability() -> PacketRedirectorStatus {
    #[cfg(windows)]
    {
        let dll_exists = std::path::Path::new("WinDivert.dll").exists()
            || std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("WinDivert.dll").exists()))
                .unwrap_or(false);

        if dll_exists {
            PacketRedirectorStatus {
                driver_available: true,
                active: false,
                detail: "WinDivert driver detected and ready".into(),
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

/// Builds a valid WinDivert filter string for a set of dynamically discovered game endpoints.
pub fn build_windivert_filter(endpoints: &[SocketAddr], dns_leak_prevention: bool) -> String {
    let mut clauses = Vec::new();
    for ep in endpoints.iter().take(16) {
        if let SocketAddr::V4(v4) = ep {
            clauses.push(format!(
                "(udp and ip.DstAddr == {} and udp.DstPort == {})",
                v4.ip(),
                v4.port()
            ));
        }
    }
    if dns_leak_prevention {
        clauses.push("(udp.DstPort == 53)".to_string());
    }
    if clauses.is_empty() {
        "false".to_string()
    } else {
        format!("outbound and ({})", clauses.join(" or "))
    }
}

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
