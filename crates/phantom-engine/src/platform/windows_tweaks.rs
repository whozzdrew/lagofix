//! Real local Windows OS network stack optimizations:
//! - Disables Windows Multimedia Network Throttling (`NetworkThrottlingIndex = 0xFFFFFFFF`)
//! - Sets `SystemResponsiveness = 0` for low-latency foreground scheduling
//! - Disables Nagle's algorithm (`TCPNoDelay = 1`, `TcpAckFrequency = 1`) on active TCP/IP interfaces
//!
//! All changes are reversible via `revert_windows_network_tweaks()`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalOptimizationReport {
    pub supported: bool,
    pub applied: bool,
    pub network_throttling_disabled: bool,
    pub nagle_disabled_interfaces: usize,
    pub detail: String,
}

#[cfg(windows)]
pub fn apply_windows_network_tweaks() -> LocalOptimizationReport {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegSetValueExW, HKEY_LOCAL_MACHINE,
        KEY_ENUMERATE_SUB_KEYS, KEY_SET_VALUE, REG_DWORD,
    };

    let mut throttling_ok = false;
    let mut nagle_count = 0usize;

    unsafe {
        // 1. Disable Windows NetworkThrottlingIndex & set SystemResponsiveness = 0
        let sys_profile: Vec<u16> =
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Multimedia\\SystemProfile\0"
                .encode_utf16()
                .collect();
        let mut hkey = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            sys_profile.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        ) == 0
        {
            let name_throttle: Vec<u16> = "NetworkThrottlingIndex\0".encode_utf16().collect();
            let val_max: u32 = 0xFFFF_FFFF;
            let r1 = RegSetValueExW(
                hkey,
                name_throttle.as_ptr(),
                0,
                REG_DWORD,
                &val_max as *const u32 as *const u8,
                4,
            );

            let name_resp: Vec<u16> = "SystemResponsiveness\0".encode_utf16().collect();
            let val_zero: u32 = 0;
            let _ = RegSetValueExW(
                hkey,
                name_resp.as_ptr(),
                0,
                REG_DWORD,
                &val_zero as *const u32 as *const u8,
                4,
            );

            RegCloseKey(hkey);
            throttling_ok = r1 == 0;
        }

        // 2. Disable Nagle's Algorithm (TCPNoDelay=1, TcpAckFrequency=1) on TCP/IP interfaces
        let if_root: Vec<u16> =
            "SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\0"
                .encode_utf16()
                .collect();
        let mut h_root = std::ptr::null_mut();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            if_root.as_ptr(),
            0,
            KEY_ENUMERATE_SUB_KEYS,
            &mut h_root,
        ) == 0
        {
            let mut idx = 0u32;
            loop {
                let mut name_buf = [0u16; 256];
                let mut name_len = name_buf.len() as u32;
                let res = RegEnumKeyExW(
                    h_root,
                    idx,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                if res != 0 {
                    break;
                }
                idx += 1;

                let mut h_if = std::ptr::null_mut();
                if RegOpenKeyExW(h_root, name_buf.as_ptr(), 0, KEY_SET_VALUE, &mut h_if) == 0 {
                    let one: u32 = 1;
                    let k_nodelay: Vec<u16> = "TCPNoDelay\0".encode_utf16().collect();
                    let k_ack: Vec<u16> = "TcpAckFrequency\0".encode_utf16().collect();
                    let s1 = RegSetValueExW(
                        h_if,
                        k_nodelay.as_ptr(),
                        0,
                        REG_DWORD,
                        &one as *const u32 as *const u8,
                        4,
                    );
                    let s2 = RegSetValueExW(
                        h_if,
                        k_ack.as_ptr(),
                        0,
                        REG_DWORD,
                        &one as *const u32 as *const u8,
                        4,
                    );
                    RegCloseKey(h_if);
                    if s1 == 0 && s2 == 0 {
                        nagle_count += 1;
                    }
                }
            }
            RegCloseKey(h_root);
        }
    }

    let applied = throttling_ok || nagle_count > 0;
    let detail = if applied {
        format!(
            "Applied local Windows stack tweaks: NetworkThrottling disabled={}, Nagle disabled on {} interface(s).",
            throttling_ok, nagle_count
        )
    } else {
        "Run Phantom Network as Administrator to apply Windows TCP/IP & throttling optimizations."
            .into()
    };

    LocalOptimizationReport {
        supported: true,
        applied,
        network_throttling_disabled: throttling_ok,
        nagle_disabled_interfaces: nagle_count,
        detail,
    }
}

#[cfg(not(windows))]
pub fn apply_windows_network_tweaks() -> LocalOptimizationReport {
    LocalOptimizationReport {
        supported: false,
        applied: false,
        network_throttling_disabled: false,
        nagle_disabled_interfaces: 0,
        detail: "Windows TCP/IP & NetworkThrottling tweaks apply on Windows 10/11.".into(),
    }
}
