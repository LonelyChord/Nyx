// Pure Win32 default audio output device query (zero extra crate dependencies).
// Matches mainline Nyx's Cinema Mode device pill (e.g. "喇叭 · SD10i Audio").

#[derive(Clone, Debug, Default)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub kind: String,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::AudioDeviceInfo;
    use std::ffi::c_void;

    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;
    const DRV_QUERYFUNCTIONINSTANCEID: u32 = 0x0811;
    const DRV_QUERYFUNCTIONINSTANCEIDSIZE: u32 = 0x0812;

    #[link(name = "winmm")]
    extern "system" {
        fn waveOutMessage(hwo: *mut c_void, u_msg: u32, dw1: usize, dw2: usize) -> u32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            lp_sub_key: *const u16,
            lp_value: *const u16,
            dw_flags: u32,
            pdw_type: *mut u32,
            pv_data: *mut c_void,
            pcb_data: *mut u32,
        ) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_reg_sz(sub_key: &str, value_name: &str) -> Option<String> {
        let sub_w = to_wide(sub_key);
        let val_w = to_wide(value_name);
        let mut bytes: u32 = 0;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut bytes,
            )
        };
        if rc != 0 || bytes < 2 || bytes > 4096 {
            return None;
        }
        let mut buf = vec![0u16; (bytes as usize + 1) / 2];
        let rc2 = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                sub_w.as_ptr(),
                val_w.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut c_void,
                &mut bytes,
            )
        };
        if rc2 != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if text.is_empty() { None } else { Some(text) }
    }

    fn query_endpoint_id(idx: usize) -> Option<String> {
        let mut size_bytes: u32 = 0;
        let rc1 = unsafe {
            waveOutMessage(
                idx as *mut c_void,
                DRV_QUERYFUNCTIONINSTANCEIDSIZE,
                (&mut size_bytes as *mut u32) as usize,
                0,
            )
        };
        if rc1 != 0 || size_bytes < 4 || size_bytes > 2048 {
            return None;
        }
        let mut buf = vec![0u16; (size_bytes as usize + 1) / 2 + 1];
        let rc2 = unsafe {
            waveOutMessage(
                idx as *mut c_void,
                DRV_QUERYFUNCTIONINSTANCEID,
                buf.as_mut_ptr() as usize,
                size_bytes as usize,
            )
        };
        if rc2 != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let id = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        if id.is_empty() { None } else { Some(id) }
    }

    pub fn get_default_output_device() -> AudioDeviceInfo {
        let Some(endpoint_id) = query_endpoint_id(0) else {
            return AudioDeviceInfo {
                name: "系統音訊輸出".to_string(),
                kind: "speaker".to_string(),
            };
        };
        let guid = endpoint_id
            .rsplit('.')
            .next()
            .filter(|g| g.starts_with('{') && g.ends_with('}'));

        let name = if let Some(g) = guid {
            let props_key = format!(
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{}\Properties",
                g
            );
            let p2 = read_reg_sz(&props_key, "{a45c254e-df1c-4efd-8020-67d146a850e0},2");
            let p6 = read_reg_sz(&props_key, "{b3f8fa53-0004-438e-9003-51a46e139bfc},6");
            let p14 = read_reg_sz(&props_key, "{a45c254e-df1c-4efd-8020-67d146a850e0},14");
            match (p2, p6, p14) {
                (Some(role), Some(dev), _) => {
                    if dev.to_lowercase().contains(&role.to_lowercase()) {
                        dev
                    } else {
                        format!("{} · {}", role, dev)
                    }
                }
                (_, Some(dev), _) => dev,
                (_, _, Some(full)) => full,
                (Some(role), None, None) => role,
                _ => "系統音訊輸出".to_string(),
            }
        } else {
            "系統音訊輸出".to_string()
        };

        let lower = name.to_lowercase();
        let kind = if lower.contains("headphone")
            || lower.contains("headset")
            || lower.contains("airpod")
            || lower.contains("earpod")
            || lower.contains("buds")
            || lower.contains("耳機")
            || lower.contains("耳机")
            || lower.contains("頭戴")
            || lower.contains("ヘッドホン")
        {
            "headphones"
        } else {
            "speaker"
        };

        AudioDeviceInfo {
            name,
            kind: kind.to_string(),
        }
    }
}

pub fn get_default_output_device() -> AudioDeviceInfo {
    #[cfg(target_os = "windows")]
    {
        imp::get_default_output_device()
    }
    #[cfg(not(target_os = "windows"))]
    {
        AudioDeviceInfo {
            name: "Audio Output".to_string(),
            kind: "speaker".to_string(),
        }
    }
}
