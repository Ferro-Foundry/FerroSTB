use crate::adb;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct TelemetrySnapshot {
    pub header_line: String,
    pub sub_line: String,
    pub temp_display: String,
    pub temp_status: String,
    pub temp_ratio: f32,
    pub ram_display: String,
    pub ram_sub: String,
    pub ram_ratio: f32,
    pub storage_display: String,
    pub storage_sub: String,
    pub storage_ratio: f32,
    pub model: String,
    pub board_soc: String,
    pub firmware: String,
    pub kernel: String,
    pub security_patch: String,
    pub boot_security: String,
    pub display_mode: String,
    pub network_info: String,
    pub uptime: String,
    pub display_edid: String,
    pub top_rss: String,
}

fn clean_prop(adb_bin: &Path, target: &str, prop: &str) -> String {
    adb::adb_shell(adb_bin, target, &["getprop", prop])
        .trim()
        .to_string()
}

fn read_cpu_temp_c(adb_bin: &Path, target: &str) -> Option<f64> {
    for zone in [
        "/sys/class/thermal/thermal_zone0/temp",
        "/sys/class/thermal/thermal_zone1/temp",
    ] {
        let raw = adb::adb_shell(adb_bin, target, &["cat", zone]);
        if let Ok(v) = raw.trim().parse::<f64>() {
            if v > 0.0 {
                return Some(if v > 1000.0 { v / 1000.0 } else { v });
            }
        }
    }

    let dump = adb::adb_shell(adb_bin, target, &["dumpsys", "thermalservice"]);
    for line in dump.lines() {
        if let Some(pos) = line.find("mValue=") {
            let after = &line[pos + 7..];
            let num_str: String = after
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if let Ok(v) = num_str.parse::<f64>() {
                if v > 5.0 && v < 120.0 {
                    return Some(v);
                }
            }
        }
    }
    None
}

pub fn collect_telemetry(adb_bin: &Path, target: &str) -> TelemetrySnapshot {
    let model = {
        let m = clean_prop(adb_bin, target, "ro.product.model");
        if m.is_empty() { "JioSTB".to_string() } else { m }
    };
    let board = clean_prop(adb_bin, target, "ro.product.board");
    let platform = clean_prop(adb_bin, target, "ro.board.platform");
    let abi = clean_prop(adb_bin, target, "ro.product.cpu.abilist");
    let android_ver = clean_prop(adb_bin, target, "ro.build.version.release");
    let build_id = clean_prop(adb_bin, target, "ro.build.display.id");
    let security_patch = clean_prop(adb_bin, target, "ro.build.version.security_patch");
    let active_slot = {
        let s = clean_prop(adb_bin, target, "ro.boot.slot_suffix");
        if s.is_empty() { "non-AB".to_string() } else { s }
    };
    let avb_state = {
        let v = clean_prop(adb_bin, target, "ro.boot.verifiedbootstate");
        if v.is_empty() { "green".to_string() } else { v }
    };
    let lock_state = {
        let f = clean_prop(adb_bin, target, "ro.boot.flash.locked");
        if f.is_empty() {
            let vb = clean_prop(adb_bin, target, "ro.boot.vbmeta.device_state");
            if vb.is_empty() { "locked".to_string() } else { vb }
        } else {
            f
        }
    };

    let kernel = adb::adb_shell(adb_bin, target, &["uname", "-r"]).trim().to_string();
    let selinux = adb::adb_shell(adb_bin, target, &["getenforce"]).trim().to_string();

    // CPU Temperature
    let (temp_display, temp_status, temp_ratio) = match read_cpu_temp_c(adb_bin, target) {
        Some(c) => {
            let status = if c < 55.0 {
                "OPTIMAL"
            } else if c < 72.0 {
                "WARM"
            } else {
                "HIGH"
            };
            let ratio = ((c / 95.0) as f32).clamp(0.05, 1.0);
            (format!("{:.1} °C", c), status.to_string(), ratio)
        }
        None => ("N/A".to_string(), "SENSOR LOCKED".to_string(), 0.0),
    };

    // RAM (/proc/meminfo)
    let meminfo = adb::adb_shell(adb_bin, target, &["cat", "/proc/meminfo"]);
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    let mut free_kb = 0u64;
    for line in meminfo.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            match parts[0] {
                "MemTotal:" => total_kb = parts[1].parse().unwrap_or(0),
                "MemAvailable:" => avail_kb = parts[1].parse().unwrap_or(0),
                "MemFree:" => free_kb = parts[1].parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    let eff_avail_kb = if avail_kb > 0 { avail_kb } else { free_kb };
    let used_mb = total_kb.saturating_sub(eff_avail_kb) / 1024;
    let total_mb = total_kb / 1024;
    let free_mb = eff_avail_kb / 1024;
    let ram_ratio = if total_mb > 0 {
        (used_mb as f32 / total_mb as f32).clamp(0.02, 1.0)
    } else {
        0.0
    };
    let ram_display = format!("{} / {} MB", used_mb, total_mb);
    let ram_sub = format!("{:.0}% active  •  {} MB free", ram_ratio * 100.0, free_mb);

    // Storage (`df -k /data`)
    let df_out = adb::adb_shell(adb_bin, target, &["df", "-k", "/data"]);
    let mut storage_display = "N/A".to_string();
    let mut storage_sub = "Internal /data partition".to_string();
    let mut storage_ratio = 0.0f32;
    if let Some(data_line) = df_out.lines().last() {
        let cols: Vec<&str> = data_line.split_whitespace().collect();
        if cols.len() >= 4 {
            let tot_kb: u64 = cols[1].parse().unwrap_or(0);
            let used_kb: u64 = cols[2].parse().unwrap_or(0);
            let avail_st_kb: u64 = cols[3].parse().unwrap_or(0);
            if tot_kb > 0 {
                let tot_gb = tot_kb as f64 / 1_048_576.0;
                let used_gb = used_kb as f64 / 1_048_576.0;
                let free_gb = avail_st_kb as f64 / 1_048_576.0;
                storage_ratio = (used_kb as f32 / tot_kb as f32).clamp(0.02, 1.0);
                storage_display = format!("{:.2} / {:.2} GB", used_gb, tot_gb);
                storage_sub = format!("{:.0}% used  •  {:.2} GB available", storage_ratio * 100.0, free_gb);
            }
        }
    }

    // Display Mode
    let wm_size = adb::adb_shell(adb_bin, target, &["wm", "size"]);
    let res_str = wm_size
        .lines()
        .last()
        .and_then(|l| l.split(':').nth(1))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "1920x1080".to_string());
    let wm_den = adb::adb_shell(adb_bin, target, &["wm", "density"]);
    let dpi_str = wm_den
        .lines()
        .last()
        .and_then(|l| l.split(':').nth(1))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "320".to_string());
    let display_mode = format!("{} @ {} dpi", res_str, dpi_str);

    // Uptime
    let uptime_raw = adb::adb_shell(adb_bin, target, &["uptime", "-p"]).trim().to_string();
    let uptime = uptime_raw
        .replace("up 0 weeks, 0 days, 0 hours, ", "up ")
        .replace("up 0 weeks, 0 days, ", "up ");

    // Network IP
    let ip_route = adb::adb_shell(adb_bin, target, &["ip", "route"]);
    let mut ip_addr = target.split(':').next().unwrap_or("Connected").to_string();
    for line in ip_route.lines() {
        if let Some(pos) = line.find("src ") {
            if let Some(ip) = line[pos + 4..].split_whitespace().next() {
                ip_addr = ip.to_string();
                break;
            }
        }
    }
    let captive = adb::adb_shell(adb_bin, target, &["settings", "get", "global", "captive_portal_mode"])
        .trim()
        .to_string();
    let network_info = format!("{}  (Captive Portal: {})", ip_addr, if captive == "0" { "Bypassed" } else { &captive });

    let soc_clean = if platform.is_empty() { board.clone() } else { platform };
    let header_line = format!(
        "{}  |  SoC: {} ({})  |  Android {}  |  {}",
        model,
        soc_clean,
        abi,
        android_ver,
        if uptime.is_empty() { "Active" } else { &uptime }
    );
    let sub_line = format!(
        "Build: {}  •  AVB: {} ({})  •  SELinux: {}  •  Slot: {}",
        build_id, avb_state, lock_state, selinux, active_slot
    );


    // Active HDMI EDID / Resolution / Refresh Rate / HDR Check (`dumpsys display`)
    let disp_dump = adb::adb_shell(adb_bin, target, &["dumpsys", "display"]);
    let mut display_edid = display_mode.clone();
    for line in disp_dump.lines() {
        if line.contains("mBaseDisplayInfo") || line.contains("DisplayDeviceInfo") {
            let mut fps_str = String::new();
            if let Some(pos) = line.find("fps=") {
                fps_str = line[pos + 4..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
            } else if let Some(pos) = line.find("fps ") {
                fps_str = line[pos + 4..]
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
            }
            let hdr_status = if line.contains("supportedHdrTypes [") && !line.contains("supportedHdrTypes []") {
                "HDR Supported"
            } else if line.contains("hdrCapabilities") && !line.contains("supportedHdrTypes=[]") {
                "HDR Capable"
            } else {
                "SDR Panel"
            };
            if !fps_str.is_empty() {
                let fps_val: f64 = fps_str.parse().unwrap_or(60.0);
                let hz_warn = if fps_val > 0.0 && fps_val < 45.0 { " (LOW Hz!)" } else { "" };
                display_edid = format!("{} @ {:.0} Hz{}  •  {}", res_str, fps_val, hz_warn, hdr_status);
            } else {
                display_edid = format!("{}  •  {}", display_mode, hdr_status);
            }
            break;
        }
    }

    // Top Resident Memory Consumers (RSS sorted in Rust -> MB)
    let ps_out = adb::adb_shell(adb_bin, target, &["ps", "-A", "-o", "RSS,NAME"]);
    let mut procs: Vec<(u64, String)> = Vec::new();
    for line in ps_out.lines().skip(1) {
        let mut parts = line.split_whitespace();
        if let (Some(rss_s), Some(name)) = (parts.next(), parts.next()) {
            if let Ok(rss_kb) = rss_s.parse::<u64>() {
                if rss_kb >= 4096 {
                    procs.push((rss_kb, name.to_string()));
                }
            }
        }
    }
    procs.sort_by(|a, b| b.0.cmp(&a.0));
    let top_rss = if procs.is_empty() {
        "Unable to read process RSS table.".to_string()
    } else {
        procs
            .into_iter()
            .take(10)
            .enumerate()
            .map(|(i, (kb, name))| format!("{:>2}. {:>5.1} MB   {}", i + 1, kb as f64 / 1024.0, name))
            .collect::<Vec<_>>()
            .join("\n")
    };

    TelemetrySnapshot {
        header_line,
        sub_line,
        temp_display,
        temp_status,
        temp_ratio,
        ram_display,
        ram_sub,
        ram_ratio,
        storage_display,
        storage_sub,
        storage_ratio,
        model,
        board_soc: format!("{} / {} ({})", board, soc_clean, abi),
        firmware: format!("Android {} ({})", android_ver, build_id),
        kernel,
        security_patch,
        boot_security: format!("AVB {} • {} • SELinux {}", avb_state, lock_state, selinux),
        display_mode,
        network_info,
        uptime: if uptime.is_empty() { "Active".to_string() } else { uptime },
        display_edid,
        top_rss,
    }
}
