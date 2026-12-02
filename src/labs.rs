use crate::adb;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HardwareReconReport {
    pub schema_version: String,
    pub model: String,
    pub board: String,
    pub platform: String,
    pub abi_list: String,
    pub android_version: String,
    pub build_display: String,
    pub build_fingerprint: String,
    pub kernel_release: String,
    pub security_patch: String,
    pub active_slot: String,
    pub verified_boot_state: String,
    pub flash_locked: String,
    pub selinux_mode: String,
    pub cve_2024_31317_eligible: bool,
    pub sdknativeservice_bin_exists: bool,
    pub sdknativeservice_found: bool,
    pub sdknativeservice_state: String,
    pub jio_sdk_disabled: bool,
    pub droidlogic_jar_present: bool,
    pub systemcontrol_hal_present: bool,
    pub env_partition_visible: bool,
    pub captive_portal_mode: String,
    pub user_setup_complete: String,
    pub inactivity_timer_present: bool,
    pub tier: String,
    pub safety_verdict: String,
    pub recommended_actions: Vec<String>,
}

fn clean_prop(adb_bin: &Path, target: &str, prop: &str) -> String {
    adb::adb_shell(adb_bin, target, &["getprop", prop])
        .trim()
        .to_string()
}

fn path_exists_via_ls(adb_bin: &Path, target: &str, remote_path: &str, needle: &str) -> bool {
    let out = adb::adb_shell(adb_bin, target, &["ls", remote_path]);
    let low = out.to_ascii_lowercase();
    low.contains(&needle.to_ascii_lowercase()) && !low.contains("no such file")
}

fn parse_asb_yyyymmdd(asb: &str) -> Option<u32> {
    let digits: String = asb.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 8 {
        digits[..8].parse::<u32>().ok()
    } else {
        None
    }
}

/// 100% Read-Only Hardware, Silicon, SELinux & Post-2024 Bridge Scanner.
/// Avoids `sh -c` quoting issues by invoking direct commands and parsing output in Rust.
pub fn run_hardware_recon(adb_bin: &Path, target: &str) -> HardwareReconReport {
    let model = clean_prop(adb_bin, target, "ro.product.model");
    let board = clean_prop(adb_bin, target, "ro.product.board");
    let platform = clean_prop(adb_bin, target, "ro.board.platform");
    let abi_list = clean_prop(adb_bin, target, "ro.product.cpu.abilist");
    let android_version = clean_prop(adb_bin, target, "ro.build.version.release");
    let build_display = clean_prop(adb_bin, target, "ro.build.display.id");
    let build_fingerprint = clean_prop(adb_bin, target, "ro.build.fingerprint");
    let security_patch = clean_prop(adb_bin, target, "ro.build.version.security_patch");
    let active_slot = clean_prop(adb_bin, target, "ro.boot.slot_suffix");
    let verified_boot_state = clean_prop(adb_bin, target, "ro.boot.verifiedbootstate");
    let flash_locked_raw = clean_prop(adb_bin, target, "ro.boot.flash.locked");
    let flash_locked = if flash_locked_raw.is_empty() {
        clean_prop(adb_bin, target, "ro.boot.vbmeta.device_state")
    } else {
        flash_locked_raw
    };
    let sdknative_svc_prop = clean_prop(adb_bin, target, "init.svc.sdknativeservice");

    let kernel_release = adb::adb_shell(adb_bin, target, &["uname", "-r"]).trim().to_string();
    let selinux_mode = adb::adb_shell(adb_bin, target, &["getenforce"]).trim().to_string();

    let sdknativeservice_bin_exists =
        path_exists_via_ls(adb_bin, target, "/system/bin/sdknativeservice", "sdknativeservice");

    let sdk_check = adb::adb_shell(adb_bin, target, &["service", "check", "com.jio.sdk.sdknativeservice"]);
    let sdknativeservice_found = sdk_check.to_ascii_lowercase().contains("found")
        && !sdk_check.to_ascii_lowercase().contains("not found");

    let disabled_sdk = adb::adb_shell(adb_bin, target, &["pm", "list", "packages", "-d", "com.jio.sdk"]);
    let jio_sdk_disabled = disabled_sdk.contains("com.jio.sdk");

    let droidlogic_jar_present =
        path_exists_via_ls(adb_bin, target, "/vendor/framework/droidlogic.jar", "droidlogic.jar");

    let sc_svc = clean_prop(adb_bin, target, "init.svc.system_control");
    let vintf_sc = adb::adb_shell(adb_bin, target, &["grep", "systemcontrol", "/vendor/etc/vintf/manifest.xml"]);
    let systemcontrol_hal_present = sc_svc.eq_ignore_ascii_case("running")
        || vintf_sc.to_ascii_lowercase().contains("systemcontrol");

    let by_name = adb::adb_shell(adb_bin, target, &["ls", "/dev/block/by-name"]);
    let env_partition_visible = by_name.lines().any(|l| l.trim() == "env")
        || path_exists_via_ls(adb_bin, target, "/dev/block/env", "env");

    let captive_portal_mode = adb::adb_shell(adb_bin, target, &["settings", "get", "global", "captive_portal_mode"])
        .trim()
        .to_string();
    let user_setup_complete = adb::adb_shell(adb_bin, target, &["settings", "get", "secure", "user_setup_complete"])
        .trim()
        .to_string();
    let inact_check = adb::adb_shell(adb_bin, target, &["pm", "list", "packages", "-e", "com.jiostb.inactivitytimer"]);
    let inactivity_timer_present = inact_check.contains("com.jiostb.inactivitytimer");

    let cve_2024_31317_eligible = parse_asb_yyyymmdd(&security_patch)
        .map(|d| d < 20240601)
        .unwrap_or(false);

    let model_up = model.to_ascii_uppercase();
    let board_up = board.to_ascii_uppercase();
    let is_restricted_secure_boot = model_up.contains("JMSD200AV2") || board_up == "AF1";

    let mut recommended_actions = Vec::new();
    let (tier, safety_verdict) = if is_restricted_secure_boot {
        recommended_actions.push("DO NOT write /dev/block/env - AF1/JMSD200Av2 Secure Boot enforces strict verification.".to_string());
        (
            "TIER C - Secure Boot Protected Board (Write-Locked)".to_string(),
            "Hardware Secure Boot boundary detected. Stay on safe ADB administration.".to_string(),
        )
    } else if cve_2024_31317_eligible && (droidlogic_jar_present || systemcontrol_hal_present) {
        recommended_actions.push(format!(
            "ASB {} (< 2024-06-01) with Amlogic ISystemControl HAL present - eligible for pre-June 2024 unlock path.",
            security_patch
        ));
        if sdknativeservice_found {
            recommended_actions.push("sdknativeservice root bridge is ALSO LIVE (uid 0 Binder bridge for stock boot_a/b backup without CVE).".to_string());
        } else if jio_sdk_disabled {
            recommended_actions.push("com.jio.sdk is disabled - click 'Restore BT Remote & com.jio.sdk' to re-enable sdknativeservice.".to_string());
        }
        (
            "TIER A - Pre-June 2024 Amlogic (Dual Path Eligible)".to_string(),
            "Both pre-June 2024 Amlogic HAL and firmware checks passed. Read-only diagnostics complete.".to_string(),
        )
    } else if sdknativeservice_found || sdknativeservice_bin_exists || jio_sdk_disabled {
        if cve_2024_31317_eligible {
            recommended_actions.push(format!(
                "ASB {} is pre-June 2024, but Amlogic droidlogic.jar / ISystemControl HAL was not found.",
                security_patch
            ));
        } else {
            recommended_actions.push("CVE-2024-31317 is patched on this firmware (ASB >= 2024-06-01).".to_string());
        }
        if sdknativeservice_found {
            recommended_actions.push("Post-2024 opening: com.jio.sdk.sdknativeservice Binder service is LIVE (uid 0 root bridge).".to_string());
        } else if jio_sdk_disabled {
            recommended_actions.push("com.jio.sdk is disabled - use 'Restore BT Remote & com.jio.sdk' to re-enable it.".to_string());
        }
        (
            "TIER B - sdknativeservice Root Bridge Detected".to_string(),
            "Jio's native SDK root service is present on this firmware (no CVE required for root shell / boot dump).".to_string(),
        )
    } else {
        recommended_actions.push("Standard ADB-only box - no pre-2024 Amlogic unlock or sdknativeservice detected.".to_string());
        (
            "TIER C - Standard ADB-Only Board".to_string(),
            "Safe ADB administration & universal fixes supported; bootloader writes locked out.".to_string(),
        )
    };

    if captive_portal_mode != "0" {
        recommended_actions.push("Tip: Run 'Fix Wi-Fi Limited + Clock Sync' in Tweaks & Remote (captive_portal_mode is not 0).".to_string());
    }
    if inactivity_timer_present || user_setup_complete == "0" {
        recommended_actions.push("Tip: Run 'Fix 28-Min Sleep & Home Key' in Tweaks & Remote.".to_string());
    }

    HardwareReconReport {
        schema_version: "1.3".to_string(),
        model: if model.is_empty() { "Unknown".to_string() } else { model },
        board: if board.is_empty() { "Unknown".to_string() } else { board },
        platform: if platform.is_empty() { "Unknown".to_string() } else { platform },
        abi_list,
        android_version,
        build_display,
        build_fingerprint,
        kernel_release,
        security_patch: if security_patch.is_empty() { "Unknown".to_string() } else { security_patch },
        active_slot: if active_slot.is_empty() { "non-AB".to_string() } else { active_slot },
        verified_boot_state: if verified_boot_state.is_empty() { "unknown".to_string() } else { verified_boot_state },
        flash_locked: if flash_locked.is_empty() { "unknown".to_string() } else { flash_locked },
        selinux_mode: if selinux_mode.is_empty() { "unknown".to_string() } else { selinux_mode },
        cve_2024_31317_eligible,
        sdknativeservice_bin_exists,
        sdknativeservice_found,
        sdknativeservice_state: if sdknative_svc_prop.is_empty() {
            if sdknativeservice_found { "running".to_string() } else { "not_found".to_string() }
        } else {
            sdknative_svc_prop
        },
        jio_sdk_disabled,
        droidlogic_jar_present,
        systemcontrol_hal_present,
        env_partition_visible,
        captive_portal_mode,
        user_setup_complete,
        inactivity_timer_present,
        tier,
        safety_verdict,
        recommended_actions,
    }
}

pub fn format_recon_summary(r: &HardwareReconReport) -> String {
    let mut lines = vec![
        format!("VERDICT : {}", r.tier),
        format!("SAFETY  : {}", r.safety_verdict),
        "------------------------------------------------------------".to_string(),
        format!("Hardware    : {} | Board: {} | SoC: {} | ABI: {}", r.model, r.board, r.platform, r.abi_list),
        format!("Firmware    : Android {} | Build: {} | Kernel: {}", r.android_version, r.build_display, r.kernel_release),
        format!("ASB Patch   : {} (CVE-2024-31317: {})", r.security_patch, if r.cve_2024_31317_eligible { "ELIGIBLE" } else { "PATCHED" }),
        format!("Boot State  : Slot={} | AVB={} | FlashLocked={} | SELinux={}", r.active_slot, r.verified_boot_state, r.flash_locked, r.selinux_mode),
        format!(
            "HAL & Bridge: sdknativeservice={} (bin={}, state={}) | droidlogic.jar={} | ISystemControl={} | env={}",
            if r.sdknativeservice_found { "LIVE" } else { "OFF" },
            if r.sdknativeservice_bin_exists { "YES" } else { "NO" },
            r.sdknativeservice_state,
            if r.droidlogic_jar_present { "YES" } else { "NO" },
            if r.systemcontrol_hal_present { "YES" } else { "NO" },
            if r.env_partition_visible { "VISIBLE" } else { "HIDDEN" },
        ),
        format!(
            "UX Health   : captive_portal_mode={} | user_setup_complete={} | 28m_sleep_pkg={}",
            r.captive_portal_mode,
            r.user_setup_complete,
            if r.inactivity_timer_present { "ACTIVE" } else { "CLEAN" },
        ),
        "------------------------------------------------------------".to_string(),
    ];
    for act in &r.recommended_actions {
        lines.push(format!("- {}", act));
    }
    lines.join("\n")
}

fn read_cpu_temp_c(adb_bin: &Path, target: &str) -> Option<f64> {
    // 1. Direct sysfs read (no sh -c quoting issues)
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

    // 2. Fallback to Android thermalservice (works even when sysfs is SELinux-denied to shell)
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

pub fn fetch_live_telemetry(adb_bin: &Path, target: &str) -> String {
    let temp_str = match read_cpu_temp_c(adb_bin, target) {
        Some(c) => format!("{:.1}°C", c),
        None => "N/A".to_string(),
    };

    // Direct `cat /proc/meminfo` parsed cleanly in Rust
    let meminfo = adb::adb_shell(adb_bin, target, &["cat", "/proc/meminfo"]);
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    let mut free_kb = 0u64;
    for line in meminfo.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            if parts[0] == "MemTotal:" {
                total_kb = parts[1].parse().unwrap_or(0);
            } else if parts[0] == "MemAvailable:" {
                avail_kb = parts[1].parse().unwrap_or(0);
            } else if parts[0] == "MemFree:" {
                free_kb = parts[1].parse().unwrap_or(0);
            }
        }
    }
    let eff_avail = if avail_kb > 0 { avail_kb } else { free_kb };
    let used_mb = total_kb.saturating_sub(eff_avail) / 1024;
    let total_mb = total_kb / 1024;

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

    let uptime_raw = adb::adb_shell(adb_bin, target, &["uptime", "-p"]).trim().to_string();
    let short_up = uptime_raw
        .replace("up 0 weeks, 0 days, 0 hours, ", "up ")
        .replace("up 0 weeks, 0 days, ", "up ")
        .replace("minutes", "min")
        .replace("hours", "h");

    format!(
        "Temp: {} | RAM: {}/{} MB | {} @{}dpi | {}",
        temp_str,
        used_mb,
        total_mb,
        res_str,
        dpi_str,
        if short_up.is_empty() { "active" } else { &short_up }
    )
}

pub fn reboot_to_fastbootd(adb_bin: &Path, target: &str) -> Result<String, String> {
    let _ = adb::adb_shell(adb_bin, target, &["reboot", "fastboot"]);
    Ok("Sent 'reboot fastboot' (userspace fastbootd).".to_string())
}
