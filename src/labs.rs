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

fn parse_asb_yyyymmdd(asb: &str) -> Option<u32> {
    let digits: String = asb.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 8 {
        digits[..8].parse::<u32>().ok()
    } else {
        None
    }
}

/// 100% Read-Only Hardware, Silicon, SELinux & Post-2024 Bridge Scanner.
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
    let flash_locked = clean_prop(adb_bin, target, "ro.boot.flash.locked");
    let sdknative_svc_prop = clean_prop(adb_bin, target, "init.svc.sdknativeservice");

    let kernel_release = adb::adb_shell(adb_bin, target, &["uname", "-r"]).trim().to_string();
    let selinux_mode = adb::adb_shell(adb_bin, target, &["getenforce"]).trim().to_string();

    let sdk_bin_check = adb::adb_shell(
        adb_bin,
        target,
        &["sh", "-c", "test -f /system/bin/sdknativeservice && echo YES || echo NO"],
    );
    let sdknativeservice_bin_exists = sdk_bin_check.trim() == "YES";

    let sdk_check = adb::adb_shell(adb_bin, target, &["service", "check", "com.jio.sdk.sdknativeservice"]);
    let sdknativeservice_found = sdk_check.to_ascii_lowercase().contains("found")
        && !sdk_check.to_ascii_lowercase().contains("not found");

    let disabled_sdk = adb::adb_shell(adb_bin, target, &["pm", "list", "packages", "-d", "com.jio.sdk"]);
    let jio_sdk_disabled = disabled_sdk.contains("com.jio.sdk");

    let droidlogic_check = adb::adb_shell(
        adb_bin,
        target,
        &["sh", "-c", "test -f /vendor/framework/droidlogic.jar && echo YES || echo NO"],
    );
    let droidlogic_jar_present = droidlogic_check.trim() == "YES";

    let syscontrol_check = adb::adb_shell(
        adb_bin,
        target,
        &["sh", "-c", "ls /vendor/bin/hw/*systemcontrol* 2>/dev/null || echo NONE"],
    );
    let systemcontrol_hal_present = !syscontrol_check.trim().is_empty() && !syscontrol_check.contains("NONE");

    let env_check = adb::adb_shell(
        adb_bin,
        target,
        &["sh", "-c", "ls /dev/block/by-name/env /dev/block/env 2>/dev/null || echo NONE"],
    );
    let env_partition_visible = !env_check.trim().is_empty() && !env_check.contains("NONE");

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
        recommended_actions.push("DO NOT write /dev/block/env — AF1/JMSD200Av2 Secure Boot enforces strict verification.".to_string());
        (
            "TIER C — Secure Boot Protected Board (Write-Locked)".to_string(),
            "Hardware Secure Boot boundary detected. Stay on safe ADB administration.".to_string(),
        )
    } else if cve_2024_31317_eligible && droidlogic_jar_present {
        recommended_actions.push("ASB < 2024-06-01 with Amlogic droidlogic.jar present (pre-June 2024 path eligible).".to_string());
        if sdknativeservice_found {
            recommended_actions.push("sdknativeservice root bridge is LIVE (no CVE needed for stock boot dump).".to_string());
        }
        (
            "TIER A — Pre-June 2024 Amlogic (Dual Path Eligible)".to_string(),
            "Eligible hardware detected. Read-only diagnostics complete.".to_string(),
        )
    } else if sdknativeservice_found || sdknativeservice_bin_exists || jio_sdk_disabled {
        recommended_actions.push("CVE-2024-31317 is patched on this firmware (ASB >= 2024-06-01).".to_string());
        if sdknativeservice_found {
            recommended_actions.push("Post-2024 opening: com.jio.sdk.sdknativeservice Binder service is LIVE.".to_string());
        } else if jio_sdk_disabled {
            recommended_actions.push("com.jio.sdk is disabled — use 'Restore BT Remote & Settings' to re-enable it.".to_string());
        }
        (
            "TIER B — Post-June 2024 (sdknativeservice Bridge Detected)".to_string(),
            "Legacy Zygote CVE is patched, but Jio SDK native service is present on this firmware.".to_string(),
        )
    } else {
        recommended_actions.push("Standard ADB-only box — no pre-2024 Amlogic unlock or sdknativeservice detected.".to_string());
        (
            "TIER C — Standard ADB-Only Board".to_string(),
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
        schema_version: "1.2".to_string(),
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
        lines.push(format!("• {}", act));
    }
    lines.join("\n")
}

pub fn fetch_live_telemetry(adb_bin: &Path, target: &str) -> String {
    let temp_raw = adb::adb_shell(
        adb_bin,
        target,
        &["sh", "-c", "cat /sys/class/thermal/thermal_zone0/temp 2>/dev/null || echo 0"],
    );
    let temp_val: f64 = temp_raw.trim().parse::<f64>().unwrap_or(0.0);
    let temp_c = if temp_val > 1000.0 { temp_val / 1000.0 } else { temp_val };

    let meminfo = adb::adb_shell(adb_bin, target, &["sh", "-c", "grep -E 'MemTotal|MemAvailable' /proc/meminfo"]);
    let mut total_kb = 0u64;
    let mut avail_kb = 0u64;
    for line in meminfo.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            if parts[0].starts_with("MemTotal") {
                total_kb = parts[1].parse().unwrap_or(0);
            } else if parts[0].starts_with("MemAvailable") {
                avail_kb = parts[1].parse().unwrap_or(0);
            }
        }
    }
    let used_mb = total_kb.saturating_sub(avail_kb) / 1024;
    let total_mb = total_kb / 1024;

    let uptime = adb::adb_shell(adb_bin, target, &["uptime", "-p"]).trim().to_string();
    let wm_size = adb::adb_shell(adb_bin, target, &["wm", "size"]).lines().last().unwrap_or("").trim().to_string();
    let wm_den = adb::adb_shell(adb_bin, target, &["wm", "density"]).lines().last().unwrap_or("").trim().to_string();

    format!(
        "CPU Temp: {:.1}°C  |  RAM: {} / {} MB used  |  {} ({})  |  Uptime: {}",
        temp_c,
        used_mb,
        total_mb,
        wm_size,
        wm_den,
        if uptime.is_empty() { "active" } else { &uptime }
    )
}

pub fn reboot_to_fastbootd(adb_bin: &Path, target: &str) -> Result<String, String> {
    let _ = adb::adb_shell(adb_bin, target, &["reboot", "fastboot"]);
    Ok("Sent 'reboot fastboot' (userspace fastbootd).".to_string())
}
