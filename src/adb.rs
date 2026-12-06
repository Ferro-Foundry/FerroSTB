use crate::assets;
use crate::logger::AppState;
use anyhow::Result;
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

pub const TVOS_PKG: &str = "com.techgenius.tvoslauncher";
pub const TVOS_HOME_COMPONENT: &str = "com.techgenius.tvoslauncher/.MainActivity";

const PROTECTED_SYSTEM_PREFIXES: &[&str] = &[
    "android",
    "com.android.",
    "com.google.",
    "com.amlogic.",
    "com.realtek.",
    "com.broadcom.",
    "com.mediatek.",
    "com.qualcomm.",
    "org.codeaurora.",
];

const PROTECTED_EXACT_PACKAGES: &[&str] = &[
    "android",
    "com.hamondev.shevery",
    "com.shevery",
    "com.techgenius.tvoslauncher",
    "com.jio.remote.btserver",
    "com.media.jio.sso.stb",
    "com.jio.RequirementService",
];

const STOCK_LAUNCHERS: &[&str] = &[
    "com.jio.stb.screens",
    "com.iwedia.ui.rjio.launcher.reliance",
    "com.jio.home",
    "com.rjil.jio.stb.home",
    "ai.rusttv.launcher",
];

const BOOT_AD_PACKAGES: &[&str] = &[
    "com.jio.stbadservice",
    "com.jio.adc.aka",
    "com.jio.adc.embedded",
    "com.jio.bioscopecontentservice",
    "com.jio.screensaver",
    "com.jio.stb.screensaver",
    "com.jio.media.stb.screensaver",
    "com.jio.systemstats",
    "com.rjil.podlogservice",
    "com.jio.stb.analytics",
];

const REDOWNLOAD_DAEMONS: &[&str] = &[
    "com.jio.httpupdate",
    "com.jio.usbupdate",
    "com.jio.fota",
    "com.jio.media.jstb.fota",
    "com.jio.stb.appstore",
    "com.jio.stb.downloadmanager",
    "com.rjil.jio.stb.commandreceiver",
    "com.jio.backgroundscheduler",
    "com.jio.bioscopecontentservice",
    "com.iwedia.httpupdate",
    "com.iwedia.updateservice",
    "com.iwedia.pvodupdateservice",
    "com.iwedia.updatercuotaservice",
];

#[derive(Clone, Debug, Serialize)]
pub struct PackageEntry {
    pub name: String,
    pub category: String, // user | system | bloat
    pub status: String,   // active | unbound | disabled
    pub protected: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct RawCmdResult {
    pub ok: bool,
    pub command: String,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

pub fn adb_exec(adb_bin: &Path, args: &[&str]) -> (bool, String, String, i32) {
    let mut cmd = Command::new(adb_bin);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) => (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string(),
            String::from_utf8_lossy(&out.stderr).to_string(),
            out.status.code().unwrap_or(-1),
        ),
        Err(e) => (false, String::new(), format!("Failed to invoke adb: {}", e), -1),
    }
}

pub fn adb_shell(adb_bin: &Path, target: &str, shell_args: &[&str]) -> String {
    let mut args = vec!["-s", target, "shell"];
    args.extend_from_slice(shell_args);
    let (_, stdout, stderr, _) = adb_exec(adb_bin, &args);
    format!("{}{}", stdout, stderr).trim().to_string()
}

pub fn auto_detect_connected_stb(adb_bin: &Path) -> Option<String> {
    let (_, out, _, _) = adb_exec(adb_bin, &["devices"]);
    for line in out.lines().skip(1) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 && parts[1] == "device" && parts[0].contains(':') {
            return Some(parts[0].to_string());
        }
    }
    None
}

pub fn connect_target(adb_bin: &Path, ip: &str) -> Result<String, String> {
    let clean = ip.trim();
    if clean.is_empty() {
        return Err("Enter a valid STB IP address (e.g. 192.168.31.181)".to_string());
    }
    let target = if clean.contains(':') {
        clean.to_string()
    } else {
        format!("{}:5555", clean)
    };
    let (_, out, err, _) = adb_exec(adb_bin, &["connect", &target]);
    let (_, state_out, _, _) = adb_exec(adb_bin, &["-s", &target, "get-state"]);
    if state_out.trim() == "device" {
        Ok(target)
    } else {
        Err(format!(
            "Could not authorize {} ({}{}). Check TV screen and approve 'Allow USB Debugging'.",
            target,
            out.trim(),
            err.trim()
        ))
    }
}

pub fn is_jhs_box(adb_bin: &Path, target: &str) -> bool {
    if !adb_shell(adb_bin, target, &["pm", "list", "packages", "com.iwedia"]).is_empty() {
        return true;
    }
    for prop in ["ro.product.model", "ro.build.product", "ro.product.device"] {
        let val = adb_shell(adb_bin, target, &["getprop", prop]).to_ascii_lowercase();
        if val.contains("jhs")
            || val.contains("bluebank")
            || val.contains("franklin")
            || val.contains("skyworth")
        {
            return true;
        }
    }
    false
}

pub fn is_protected_system_package(pkg: &str, is_jhs: bool) -> bool {
    let low = pkg.to_ascii_lowercase();
    if is_jhs && low == "com.jio.tr069client" {
        return true;
    }
    if PROTECTED_EXACT_PACKAGES.iter().any(|p| p.eq_ignore_ascii_case(pkg)) {
        return true;
    }
    if PROTECTED_SYSTEM_PREFIXES.iter().any(|prefix| low.starts_with(prefix)) {
        return true;
    }
    low.contains("btserver")
        || low.contains("bluetooth")
        || low.contains("inputmethod")
        || low.contains("webview")
        || low.contains("settings")
        || low.contains("sso")
}

pub fn is_known_bloat(pkg: &str) -> bool {
    STOCK_LAUNCHERS.contains(&pkg)
        || BOOT_AD_PACKAGES.contains(&pkg)
        || REDOWNLOAD_DAEMONS.contains(&pkg)
        || pkg == "com.jio.tr069client"
        || pkg == "insight.tr069.client"
}

pub fn neutralize_pkg(adb_bin: &Path, target: &str, pkg: &str) -> String {
    let _ = adb_shell(adb_bin, target, &["am", "force-stop", pkg]);
    let _ = adb_shell(adb_bin, target, &["pm", "clear", pkg]);
    let _ = adb_shell(adb_bin, target, &["pm", "suspend", "--user", "0", pkg]);
    let d_res = adb_shell(adb_bin, target, &["pm", "disable-user", "--user", "0", pkg]);
    let u_res = adb_shell(adb_bin, target, &["pm", "uninstall", "--user", "0", pkg]);
    if u_res.contains("Success") {
        "Unbound (user 0) & Locked".to_string()
    } else if d_res.contains("disabled") {
        "Disabled & Suspended".to_string()
    } else if u_res.is_empty() {
        "Not installed".to_string()
    } else {
        u_res
    }
}

pub fn list_packages(adb_bin: &Path, target: &str) -> Vec<PackageEntry> {
    let is_jhs = is_jhs_box(adb_bin, target);
    let user_raw = adb_shell(adb_bin, target, &["pm", "list", "packages", "-3"]);
    let all_u_raw = adb_shell(adb_bin, target, &["pm", "list", "packages", "-u"]);
    let active_raw = adb_shell(adb_bin, target, &["pm", "list", "packages"]);
    let disabled_raw = adb_shell(adb_bin, target, &["pm", "list", "packages", "-d"]);

    let user_set: HashSet<String> = user_raw
        .lines()
        .filter_map(|l| l.strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .collect();
    let active_set: HashSet<String> = active_raw
        .lines()
        .filter_map(|l| l.strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .collect();
    let disabled_set: HashSet<String> = disabled_raw
        .lines()
        .filter_map(|l| l.strip_prefix("package:"))
        .map(|s| s.trim().to_string())
        .collect();

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for line in all_u_raw.lines() {
        if let Some(pkg) = line.strip_prefix("package:") {
            let name = pkg.trim().to_string();
            if name.is_empty() || !seen.insert(name.clone()) {
                continue;
            }
            let protected = is_protected_system_package(&name, is_jhs);
            let status = if !active_set.contains(&name) {
                "unbound"
            } else if disabled_set.contains(&name) {
                "disabled"
            } else {
                "active"
            };
            let category = if user_set.contains(&name) {
                "user"
            } else if is_known_bloat(&name) {
                "bloat"
            } else {
                "system"
            };

            // Hide core active Android system packages from cluttering the UI table,
            // but show them if they were accidentally unbound/disabled so user can restore them!
            if protected && status == "active" {
                continue;
            }

            out.push(PackageEntry {
                name,
                category: category.to_string(),
                status: status.to_string(),
                protected,
            });
        }
    }

    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn install_apk_file(adb_bin: &Path, target: &str, apk_path: &Path) -> Result<String, String> {
    if !apk_path.exists() {
        return Err(format!("APK file not found: {}", apk_path.display()));
    }
    let path_str = apk_path.to_string_lossy().to_string();
    let (mut ok, mut out, mut err, _) = adb_exec(adb_bin, &["-s", target, "install", "-r", "-d", "-g", &path_str]);

    // Self-recovery: if ADB wireless socket went offline/stale, reconnect once and retry install
    let combined = format!("{}{}", out, err).to_ascii_lowercase();
    if !ok && !out.contains("Success") && (combined.contains("offline") || combined.contains("not found") || combined.contains("closed")) {
        let _ = adb_exec(adb_bin, &["connect", target]);
        let retry = adb_exec(adb_bin, &["-s", target, "install", "-r", "-d", "-g", &path_str]);
        ok = retry.0;
        out = retry.1;
        err = retry.2;
    }

    if ok || out.contains("Success") {
        Ok(format!("Installed '{}' successfully!", apk_path.file_name().unwrap_or_default().to_string_lossy()))
    } else {
        Err(format!("{}{}", out.trim(), err.trim()))
    }
}

pub fn safe_uninstall(adb_bin: &Path, target: &str, pkgs: &[String]) -> Vec<String> {
    let is_jhs = is_jhs_box(adb_bin, target);
    let mut results = Vec::new();
    for pkg in pkgs {
        if is_protected_system_package(pkg, is_jhs) {
            results.push(format!("[BLOCKED] '{}' is a protected core OS/JHS package.", pkg));
        } else {
            let st = neutralize_pkg(adb_bin, target, pkg);
            results.push(format!("{}: {}", pkg, st));
        }
    }
    results
}

pub fn restore_packages(adb_bin: &Path, target: &str, pkgs: &[String]) -> Vec<String> {
    let mut results = Vec::new();
    for pkg in pkgs {
        let r1 = adb_shell(adb_bin, target, &["cmd", "package", "install-existing", pkg]);
        let _ = adb_shell(adb_bin, target, &["pm", "unsuspend", "--user", "0", pkg]);
        let r3 = adb_shell(adb_bin, target, &["pm", "enable", pkg]);
        results.push(format!("{}: {} | {}", pkg, r1, r3));
    }
    results
}

pub fn discover_home_launchers(adb_bin: &Path, target: &str) -> Vec<String> {
    let raw = adb_shell(
        adb_bin,
        target,
        &[
            "cmd", "package", "query-activities", "--brief",
            "-a", "android.intent.action.MAIN",
            "-c", "android.intent.category.HOME",
        ],
    );
    let mut comps: Vec<String> = raw
        .lines()
        .map(|l| l.trim())
        .filter(|l| l.contains('/') && !l.starts_with("priority") && !l.starts_with("preferred"))
        .map(|l| l.split_whitespace().last().unwrap_or(l).to_string())
        .filter(|c| {
            let low = c.to_ascii_lowercase();
            !low.starts_with("com.jio.stb.screens/")
                && !low.starts_with("com.iwedia.ui.rjio.launcher.reliance/")
                && !low.contains("bluebank")
                && !low.contains("com.android.settings")
                && !low.contains("com.android.tv.settings")
        })
        .collect();
    comps.sort();
    comps.dedup();
    comps
}

pub fn grant_tvos_permissions(adb_bin: &Path, target: &str) {
    let cmds: &[&[&str]] = &[
        &["pm", "grant", TVOS_PKG, "android.permission.WRITE_SECURE_SETTINGS"],
        &["pm", "grant", TVOS_PKG, "android.permission.PACKAGE_USAGE_STATS"],
        &["pm", "grant", TVOS_PKG, "android.permission.ACCESS_FINE_LOCATION"],
        &["pm", "grant", TVOS_PKG, "android.permission.ACCESS_COARSE_LOCATION"],
        &["appops", "set", TVOS_PKG, "GET_USAGE_STATS", "allow"],
        &["appops", "set", TVOS_PKG, "SYSTEM_ALERT_WINDOW", "allow"],
        &["appops", "set", TVOS_PKG, "WRITE_SETTINGS", "allow"],
        &["appops", "set", TVOS_PKG, "ACCESS_RESTRICTED_SETTINGS", "allow"],
        &["cmd", "notification", "allow_listener", "com.techgenius.tvoslauncher/com.techgenius.tvoslauncher.MediaWatchService"],
        &["dpm", "set-active-admin", "com.techgenius.tvoslauncher/.SleepReceiver$Admin"],
        &["settings", "put", "secure", "enabled_accessibility_services", "com.techgenius.tvoslauncher/com.techgenius.tvoslauncher.PowerService"],
        &["settings", "put", "secure", "accessibility_enabled", "1"],
        &["dumpsys", "deviceidle", "whitelist", "+com.techgenius.tvoslauncher"],
    ];
    for c in cmds {
        let _ = adb_shell(adb_bin, target, c);
    }
}

pub fn fix_home_button(adb_bin: &Path, target: &str) -> Vec<String> {
    let mut log = Vec::new();
    for pkg in STOCK_LAUNCHERS {
        let st = neutralize_pkg(adb_bin, target, pkg);
        log.push(format!("Stock launcher {}: {}", pkg, st));
    }
    let raw = adb_shell(
        adb_bin,
        target,
        &[
            "cmd", "package", "query-activities", "--brief",
            "-a", "android.intent.action.MAIN",
            "-c", "android.intent.category.HOME",
        ],
    );
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some((pkg, _)) = trimmed.split_once('/') {
            let pkg_clean = pkg.split_whitespace().last().unwrap_or(pkg);
            if pkg_clean.contains("jio") || pkg_clean.contains("iwedia") || pkg_clean.contains("bluebank") {
                let st = neutralize_pkg(adb_bin, target, pkg_clean);
                log.push(format!("Dynamic stock resolver {}: {}", pkg_clean, st));
            }
        }
    }
    if let Some(first) = discover_home_launchers(adb_bin, target).first() {
        let _ = adb_shell(adb_bin, target, &["cmd", "package", "set-home-activity", first]);
        log.push(format!("Locked default Home -> {}", first));
    }
    log
}

pub fn activate_launcher(adb_bin: &Path, target: &str, component: &str) -> Vec<String> {
    let mut log = Vec::new();
    let pkg = component.split('/').next().unwrap_or("");
    if !pkg.is_empty() {
        let _ = adb_shell(adb_bin, target, &["pm", "unsuspend", "--user", "0", pkg]);
        let _ = adb_shell(adb_bin, target, &["pm", "enable", pkg]);
        let _ = adb_shell(adb_bin, target, &["pm", "grant", pkg, "android.permission.WRITE_SECURE_SETTINGS"]);
        let _ = adb_shell(adb_bin, target, &["dumpsys", "deviceidle", "whitelist", &format!("+{}", pkg)]);
    }
    log.extend(fix_home_button(adb_bin, target));
    let res = adb_shell(adb_bin, target, &["cmd", "package", "set-home-activity", component]);
    let _ = adb_shell(adb_bin, target, &["am", "start", "-n", component]);
    log.push(format!("Default Home set to {} ({})", component, res));
    log
}

pub fn supercharge_tvos(adb_bin: &Path, target: &str, runtime_dir: &Path) -> Vec<String> {
    let mut log = Vec::new();
    let tvos_apk = runtime_dir.join("tvOS-Launcher.apk");
    match install_apk_file(adb_bin, target, &tvos_apk) {
        Ok(m) => log.push(m),
        Err(e) => log.push(format!("Install warning: {}", e)),
    }
    grant_tvos_permissions(adb_bin, target);
    log.push("Granted tvOS Launcher WRITE_SECURE_SETTINGS, Notification Listener, Admin & Accessibility".to_string());
    log.extend(activate_launcher(adb_bin, target, TVOS_HOME_COMPONENT));
    log
}

pub fn remove_boot_ads(adb_bin: &Path, target: &str) -> Vec<String> {
    let mut log = Vec::new();
    for pkg in BOOT_AD_PACKAGES {
        let st = neutralize_pkg(adb_bin, target, pkg);
        log.push(format!("{}: {}", pkg, st));
    }
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "screensaver_enabled", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "screensaver_activate_on_dock", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "screensaver_activate_on_sleep", "0"]);
    log.push("Disabled promo screensavers and boot ad injectors.".to_string());
    log
}

pub fn block_auto_redownloads(adb_bin: &Path, target: &str, keyword: Option<&str>) -> Vec<String> {
    let mut log = Vec::new();
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "ota_disable_automatic_update", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "package_verifier_enable", "0"]);

    let is_jhs = is_jhs_box(adb_bin, target);
    for pkg in REDOWNLOAD_DAEMONS {
        let st = neutralize_pkg(adb_bin, target, pkg);
        log.push(format!("{}: {}", pkg, st));
    }

    if !is_jhs {
        log.push(format!("com.jio.tr069client: {}", neutralize_pkg(adb_bin, target, "com.jio.tr069client")));
        log.push(format!("insight.tr069.client: {}", neutralize_pkg(adb_bin, target, "insight.tr069.client")));
    } else {
        log.push("[JHS PROTECTED] Keeping com.jio.tr069client enabled so port 5555 survives reboots.".to_string());
    }

    let mut keywords = vec!["etv".to_string(), "eenadu".to_string()];
    if let Some(kw) = keyword {
        let trimmed = kw.trim().to_ascii_lowercase();
        if !trimmed.is_empty() {
            keywords.push(trimmed);
        }
    }

    for kw in keywords {
        let matches = adb_shell(adb_bin, target, &["pm", "list", "packages", &kw]);
        for line in matches.lines() {
            if let Some(pkg) = line.strip_prefix("package:") {
                let pkg = pkg.trim();
                if !pkg.is_empty() && !is_protected_system_package(pkg, is_jhs) {
                    let st = neutralize_pkg(adb_bin, target, pkg);
                    log.push(format!("Blocked '{}' (match '{}'): {}", pkg, kw, st));
                }
            }
        }
    }
    log
}

pub fn boost_performance(adb_bin: &Path, target: &str, scale: &str) -> Vec<String> {
    let mut log = Vec::new();
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "window_animation_scale", scale]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "transition_animation_scale", scale]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "animator_duration_scale", scale]);
    let _ = adb_shell(adb_bin, target, &["pm", "trim-caches", "999999999999"]);
    let _ = adb_shell(adb_bin, target, &["am", "kill-all"]);
    log.push(format!("Animation scales set to {}x, package caches trimmed & idle tasks cleared.", scale));
    let mem = adb_shell(adb_bin, target, &["cat", "/proc/meminfo"]);
    for line in mem.lines().take(3) {
        log.push(line.to_string());
    }
    log
}

pub fn set_private_dns(adb_bin: &Path, target: &str, host: Option<&str>) -> String {
    match host {
        Some(h) if !h.trim().is_empty() => {
            let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "private_dns_mode", "hostname"]);
            let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "private_dns_specifier", h.trim()]);
            format!("Private DNS switched to '{}'", h.trim())
        }
        _ => {
            let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "private_dns_mode", "off"]);
            "Private DNS turned OFF (using router/DHCP DNS)".to_string()
        }
    }
}

pub fn backup_apk(adb_bin: &Path, target: &str, pkg: &str) -> Result<String, String> {
    let path_out = adb_shell(adb_bin, target, &["pm", "path", pkg]);
    let remote = path_out
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("package:"))
        .map(|s| s.trim())
        .ok_or_else(|| format!("Could not resolve APK path for '{}'", pkg))?;

    let _ = fs::create_dir_all("apk_backups");
    let dest = format!("apk_backups/{}.apk", pkg);
    let (ok, out, err, _) = adb_exec(adb_bin, &["-s", target, "pull", remote, &dest]);
    if ok {
        Ok(format!("Backed up {} -> {}", pkg, dest))
    } else {
        Err(format!("{}{}", out.trim(), err.trim()))
    }
}

pub fn remote_action(adb_bin: &Path, target: &str, action: &str, text: Option<&str>) -> Result<String, String> {
    match action {
        "settings" => {
            let _ = adb_shell(adb_bin, target, &["am", "start", "-a", "android.settings.SETTINGS"]);
            Ok("Opened Stock Android Settings on TV".to_string())
        }
        "dev_options" => {
            let _ = adb_shell(adb_bin, target, &["am", "start", "-a", "android.settings.APPLICATION_DEVELOPMENT_SETTINGS"]);
            Ok("Opened Developer Options on TV".to_string())
        }
        "home" => {
            let _ = adb_shell(adb_bin, target, &["input", "keyevent", "KEYCODE_HOME"]);
            Ok("Sent HOME button press to TV".to_string())
        }
        "back" => {
            let _ = adb_shell(adb_bin, target, &["input", "keyevent", "KEYCODE_BACK"]);
            Ok("Sent BACK button press to TV".to_string())
        }
        "text" => {
            let txt = text.unwrap_or("").trim().replace(' ', "%s");
            if txt.is_empty() {
                return Err("Text cannot be empty".to_string());
            }
            let _ = adb_shell(adb_bin, target, &["input", "text", &txt]);
            Ok("Sent text to TV input field".to_string())
        }
        _ => Err("Unknown remote action".to_string()),
    }
}

pub fn capture_screenshot_bytes(adb_bin: &Path, target: &str) -> Result<Vec<u8>, String> {
    let runtime = assets::extract_adb_only().map_err(|e| e.to_string())?;
    let local_png = runtime.join("stb_screenshot.png");
    let _ = adb_shell(adb_bin, target, &["screencap", "-p", "/sdcard/stb_screen.png"]);
    let (ok, out, err, _) = adb_exec(
        adb_bin,
        &["-s", target, "pull", "/sdcard/stb_screen.png", local_png.to_str().unwrap()],
    );
    let _ = adb_shell(adb_bin, target, &["rm", "/sdcard/stb_screen.png"]);
    if !ok {
        return Err(format!("Screenshot pull failed: {}{}", out.trim(), err.trim()));
    }
    fs::read(&local_png).map_err(|e| e.to_string())
}

pub fn reboot_action(adb_bin: &Path, target: &str, mode: &str) -> Result<String, String> {
    match mode {
        "normal" => {
            let _ = adb_exec(adb_bin, &["-s", target, "reboot"]);
            Ok("Reboot command sent to STB".to_string())
        }
        "tcpip" => {
            let _ = adb_exec(adb_bin, &["-s", target, "tcpip", "5555"]);
            Ok("Restarted Wireless ADB daemon on port 5555".to_string())
        }
        "recovery" => {
            let _ = adb_exec(adb_bin, &["-s", target, "reboot", "recovery"]);
            Ok("Rebooting STB into Recovery Mode".to_string())
        }
        "bootloader" => {
            let _ = adb_exec(adb_bin, &["-s", target, "reboot", "bootloader"]);
            Ok("Rebooting STB into Bootloader / Fastboot".to_string())
        }
        _ => Err("Invalid reboot mode".to_string()),
    }
}

fn split_shell_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    for ch in input.chars() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            c if c.is_whitespace() && !in_single && !in_double => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

pub fn run_raw_adb_command(adb_bin: &Path, target: Option<&str>, raw_cmd: &str) -> RawCmdResult {
    let mut tokens = split_shell_args(raw_cmd.trim());
    if tokens.is_empty() {
        return RawCmdResult {
            ok: false,
            command: String::new(),
            stdout: String::new(),
            stderr: "Enter an ADB command (e.g. 'shell getprop ro.product.model' or 'devices')".to_string(),
            exit_code: 1,
        };
    }

    if tokens[0].eq_ignore_ascii_case("adb") || tokens[0].eq_ignore_ascii_case("adb.exe") {
        tokens.remove(0);
    }
    if tokens.is_empty() {
        return RawCmdResult {
            ok: false,
            command: "adb".to_string(),
            stdout: String::new(),
            stderr: "Missing subcommand after 'adb'".to_string(),
            exit_code: 1,
        };
    }

    let first = tokens[0].to_ascii_lowercase();
    let is_global = matches!(
        first.as_str(),
        "devices" | "connect" | "disconnect" | "kill-server" | "start-server" | "version" | "help" | "-s"
    );

    let mut final_args: Vec<String> = Vec::new();
    if !is_global {
        if let Some(t) = target {
            final_args.push("-s".to_string());
            final_args.push(t.to_string());
        }
    }
    final_args.extend(tokens);

    let arg_refs: Vec<&str> = final_args.iter().map(|s| s.as_str()).collect();
    let (ok, stdout, stderr, exit_code) = adb_exec(adb_bin, &arg_refs);
    RawCmdResult {
        ok,
        command: format!("adb {}", final_args.join(" ")),
        stdout,
        stderr,
        exit_code,
    }
}

pub async fn provision_stb(stb_ip: IpAddr, app: Arc<AppState>) -> Result<String> {
    let runtime_dir = assets::extract_runtime_assets()?;
    let adb_bin = assets::adb_bin_path(&runtime_dir);
    let tvos_apk = runtime_dir.join("tvOS-Launcher.apk");
    let shevery_apk = runtime_dir.join("shevery-release.apk");

    let target = format!("{}:5555", stb_ip);
    let sock_addr: SocketAddr = target.parse()?;
    app.set_step(4, "Waiting for Wireless ADB (:5555)");
    app.log("ADB", "info", format!("Checking if TCP port 5555 is open on {}...", stb_ip));

    let mut port_open = false;
    for i in 0..60 {
        if app.is_cancelled() {
            anyhow::bail!("Cancelled by user");
        }
        if timeout(Duration::from_millis(1200), TcpStream::connect(&sock_addr))
            .await
            .map(|r| r.is_ok())
            .unwrap_or(false)
        {
            port_open = true;
            if let Ok(mut st) = app.inner.lock() {
                st.port5555_open = true;
            }
            app.log("ADB", "ok", format!("Port 5555 is OPEN on {}!", stb_ip));
            break;
        }
        if i == 5 {
            app.log(
                "ADB",
                "warn",
                "Still waiting for port 5555 -- if CWMP succeeded, cold-reboot STB or toggle USB Debugging ON.",
            );
        }
        sleep(Duration::from_secs(2)).await;
    }

    if !port_open {
        let (cwmp_ok, tls_rej, patched_fw, dns_hits, ntp_ok, http_ok) = app
            .inner
            .lock()
            .map(|st| {
                (
                    st.cwmp_set_ok,
                    st.tls_rejection.clone(),
                    st.patched_firmware_detected,
                    st.dns_spoof_count,
                    st.ntp_synced,
                    st.captive_passed,
                )
            })
            .unwrap_or((false, None, false, 0, false, false));

        if patched_fw {
            app.set_failure(
                "CWMP / Firmware",
                "Patched Firmware Detected (11.4.5+)",
                format!(
                    "Your network, DNS, and NTP worked (DNS hits: {}, NTP synced: {}, Captive 204: {}), but port :8443 rejected BOTH JHS (eMudhra) and JMS (RILROOTCA) certificates with SSL alert 48 (unknown ca).",
                    dns_hits, ntp_ok, http_ok
                ),
                vec![
                    "Stop cold-booting -- your network, DNS, and NTP setup already succeeded.",
                    "Check Settings -> About on your STB for patched 11.4.5 (Nov 2026+) firmware, which blocks the TR-069 unlock.",
                    "SAFETY WARNING: Never flash v1 Amlogic USB Burning Tool / Android 9 images onto v2 JioOS 2.0 hardware.",
                ],
            );
        } else if let Some(rej) = tls_rej {
            app.set_failure(
                "CWMP / TLS",
                "STB Rejected TLS Certificate (Port 5555 Never Opened)",
                rej,
                vec![
                    "JHSB200 / JHSC200 / JHSD200 require JHS mode with eMudhra forged_chain.pem.",
                    "JMSC200A / JMSB200A require JMS mode with RILROOTCA acs_chain.pem.",
                    "Verify the STB clock synced via NTP (:123) and cold-boot by pulling the 12V plug.",
                ],
            );
        } else if cwmp_ok {
            app.set_failure(
                "ADB :5555",
                "CWMP Succeeded, But Port 5555 Timed Out",
                format!("TR-069 accepted SetParameterValues, yet {}:5555 stayed closed after 120s.", stb_ip),
                vec![
                    "Pull the 12V DC power plug from the STB for 5 seconds and reconnect it.",
                    "Or open Developer Options on the STB and toggle USB Debugging OFF then ON.",
                ],
            );
        } else {
            app.set_failure(
                "ADB :5555",
                "Timed Out Waiting for Port 5555",
                format!("No TR-069 SetParameterValues success and {}:5555 remained closed.", stb_ip),
                vec![
                    "Ensure STB Static IP DNS 1 matches your Host LAN IP and DNS 2 is 0.0.0.0 / blank.",
                    "Unplug the router fiber cable if Jio's cloud ACS is racing your PC.",
                    "Pull the 12V power cord (do not use remote standby) and wait 60 seconds.",
                ],
            );
        }
        anyhow::bail!("Timed out waiting for port 5555");
    }

    app.log("ADB", "info", format!("Connecting to {} -- click 'Allow USB Debugging' on your TV!", target));
    let mut connected = false;
    for _ in 0..35 {
        if app.is_cancelled() {
            anyhow::bail!("Cancelled by user");
        }
        let adb_c = adb_bin.clone();
        let tgt_c = target.clone();
        let is_dev = tokio::task::spawn_blocking(move || {
            let _ = adb_exec(&adb_c, &["connect", &tgt_c]);
            let (_, out, _, _) = adb_exec(&adb_c, &["-s", &tgt_c, "get-state"]);
            out.trim() == "device"
        })
        .await
        .unwrap_or(false);

        if is_dev {
            connected = true;
            if let Ok(mut st) = app.inner.lock() {
                st.adb_authorized = true;
            }
            app.log("ADB", "ok", format!("Authorized & connected to {}!", target));
            break;
        }
        sleep(Duration::from_secs(2)).await;
    }

    if !connected {
        app.set_failure(
            "ADB Auth",
            "USB Debugging Authorization Not Approved",
            format!("Connected to {}, but the TV prompt was not accepted within 70 seconds.", target),
            vec![
                "Check your TV screen for the 'Allow USB Debugging?' dialog.",
                "Tick 'Always allow from this computer' and press OK with the Jio remote.",
                "Then click Connect in the top bar or re-run Provisioning.",
            ],
        );
        anyhow::bail!("ADB authorization timed out");
    }

    app.set_step(5, "Sideloading Launchers & Hardening STB");
    let adb_run = adb_bin.clone();
    let tgt_run = target.clone();
    let app_run = app.clone();

    let summary = tokio::task::spawn_blocking(move || {
        let mut done_items = Vec::new();

        app_run.log("ADB", "info", "Persisting ADB and disabling OTA package verifiers...");
        let _ = adb_shell(&adb_run, &tgt_run, &["settings", "put", "global", "adb_enabled", "1"]);
        let _ = adb_shell(&adb_run, &tgt_run, &["settings", "put", "global", "ota_disable_automatic_update", "1"]);
        let _ = adb_shell(&adb_run, &tgt_run, &["settings", "put", "global", "package_verifier_enable", "0"]);
        done_items.push("Persistent Wireless ADB enabled & OTA verifier disabled".to_string());

        app_run.log("ADB", "info", "Sideloading & supercharging tvOS Launcher...");
        match install_apk_file(&adb_run, &tgt_run, &tvos_apk) {
            Ok(m) => app_run.log("ADB", "ok", m),
            Err(e) => app_run.log("ADB", "warn", format!("tvOS Launcher install warning: {}", e)),
        }
        grant_tvos_permissions(&adb_run, &tgt_run);
        done_items.push("tvOS Launcher installed with full privileged permissions".to_string());

        app_run.log("ADB", "info", "Sideloading & granting privileged access to Shevery Manager...");
        match install_apk_file(&adb_run, &tgt_run, &shevery_apk) {
            Ok(m) => app_run.log("ADB", "ok", m),
            Err(e) => app_run.log("ADB", "warn", format!("Shevery install warning: {}", e)),
        }
        let shevery_cmds: &[&[&str]] = &[
            &["pm", "grant", "com.hamondev.shevery", "android.permission.WRITE_SECURE_SETTINGS"],
            &["pm", "grant", "com.hamondev.shevery", "android.permission.DUMP"],
            &["pm", "grant", "com.hamondev.shevery", "android.permission.PACKAGE_USAGE_STATS"],
            &["appops", "set", "com.hamondev.shevery", "GET_USAGE_STATS", "allow"],
            &["appops", "set", "com.hamondev.shevery", "WRITE_SETTINGS", "allow"],
            &["appops", "set", "com.hamondev.shevery", "RUN_IN_BACKGROUND", "allow"],
            &["appops", "set", "com.hamondev.shevery", "RUN_ANY_IN_BACKGROUND", "allow"],
            &["dumpsys", "deviceidle", "whitelist", "+com.hamondev.shevery"],
        ];
        for c in shevery_cmds {
            let _ = adb_shell(&adb_run, &tgt_run, c);
        }
        done_items.push("Shevery Manager installed & battery-whitelisted".to_string());

        app_run.log("ADB", "info", "Neutralizing stock Jio / Iwedia launchers & locking Home button...");
        let _ = activate_launcher(&adb_run, &tgt_run, TVOS_HOME_COMPONENT);
        done_items.push("Stock Jio Launchers disabled -- Home button locked to tvOS Launcher".to_string());

        app_run.log("ADB", "info", "Removing boot ads, ad injectors & promo screensavers...");
        let _ = remove_boot_ads(&adb_run, &tgt_run);
        done_items.push("Startup boot ads & screensaver promos neutralized".to_string());

        app_run.log("ADB", "info", "Blocking silent app auto-redownloads (ETV, FOTA & Iwedia)...");
        let is_jhs = is_jhs_box(&adb_run, &tgt_run);
        let _ = block_auto_redownloads(&adb_run, &tgt_run, None);
        if is_jhs {
            app_run.log("ADB", "ok", "JHS box detected: preserved com.jio.tr069client so port 5555 survives reboots.");
            done_items.push("JHS Auto-Redownload & Iwedia OTA shield active (tr069client preserved for ADB)".to_string());
        } else {
            done_items.push("JMS FOTA, tr069client & silent app push daemons blocked".to_string());
        }

        done_items
    })
    .await?;

    app.log("SUCCESS", "ok", format!("FerroSTB v{} provisioning complete for {}!", env!("CARGO_PKG_VERSION"), target));
    app.set_success(target.clone(), summary);
    Ok(target)
}

pub fn sync_clock_and_fix_ntp(adb_bin: &Path, target: &str) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let epoch_ms = now.as_millis().to_string();

    // 1. Re-enable automatic network time & timezone and point NTP to Google Public NTP
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "auto_time", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "auto_time_zone", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "ntp_server", "time.google.com"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "ntp_timeout", "15000"]);

    // 2. Push current PC timestamp immediately so HTTPS/TLS works without rebooting
    let _ = adb_shell(adb_bin, target, &["cmd", "alarm", "set-time", &epoch_ms]);

    // 3. Check if Private DNS (DoT) is active — DoT blocks DNS resolution on cold boot before NTP syncs
    let dns_mode = adb_shell(adb_bin, target, &["settings", "get", "global", "private_dns_mode"])
        .trim()
        .to_string();

    if dns_mode == "hostname" {
        "Clock synced & NTP set to time.google.com (Note: Private DNS is ON -- turn it Off if cold-boot NTP fails)".to_string()
    } else {
        "Clock synced to PC time & auto-NTP fixed (time.google.com)".to_string()
    }
}

// ---------------------------------------------------------------------------
// Path C: Critical Jio Package Hard-Guard (Protects BT Remote, Settings & ADB)
// ---------------------------------------------------------------------------
pub const CRITICAL_JIO_PACKAGES: &[&str] = &[
    "com.jio.remote.btserver",
    "com.jio.sdk",
    "com.jio.overlay.common",
    "com.jio.stb.bluetooth.profile.overlay",
    "com.jio.tvsettings.overlay",
    "com.rjil.jiostbsetting",
    "com.media.jio.sso.stb",
    "com.jio.tr069client",
    "com.rjl.mobileremote.receiver",
];

pub fn is_critical_jio_package(pkg: &str) -> bool {
    let low = pkg.trim().to_ascii_lowercase();
    if CRITICAL_JIO_PACKAGES.iter().any(|&p| p == low) {
        return true;
    }
    // Protect any Jio Settings/Provider/Bluetooth overlay package across firmware revisions
    if (low.starts_with("com.jio.") || low.starts_with("com.rjil.")) && low.contains("overlay") {
        return true;
    }
    false
}

/// 1-Click Rescue: Re-enables all critical Jio BT remote, SDK & Settings overlay packages.
pub fn restore_critical_jio_packages(adb_bin: &Path, target: &str) -> String {
    let mut restored = 0usize;
    for &pkg in CRITICAL_JIO_PACKAGES {
        let _ = adb_shell(adb_bin, target, &["cmd", "package", "install-existing", pkg]);
        let out = adb_shell(adb_bin, target, &["pm", "enable", pkg]);
        if out.to_ascii_lowercase().contains("enabled") {
            restored += 1;
        }
    }
    // Also restore any disabled Jio overlay packages dynamically
    let disabled = adb_shell(adb_bin, target, &["pm", "list", "packages", "-d"]);
    for line in disabled.lines() {
        if let Some(pkg) = line.trim().strip_prefix("package:") {
            if is_critical_jio_package(pkg) {
                let _ = adb_shell(adb_bin, target, &["pm", "enable", pkg]);
                restored += 1;
            }
        }
    }
    format!(
        "Verified & restored {} critical Jio BT remote / Settings / SDK package(s).",
        restored
    )
}

/// 1-Click Fix: Wi-Fi 'Limited Connection / No Internet' + Cold-Boot Clock & Auto-NTP Sync.
pub fn fix_wifi_captive_and_clock(adb_bin: &Path, target: &str) -> String {
    use std::time::{SystemTime, UNIX_EPOCH};

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let epoch_ms = now.as_millis().to_string();

    // 1. Disable broken Android captive portal probes that trigger 'No Internet' after debloating
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "captive_portal_mode", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "captive_portal_detection_enabled", "0"]);

    // 2. Fix cold-boot NTP clock drift and turn off Private DNS (DoT fails TLS before cold-boot NTP)
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "private_dns_mode", "off"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "auto_time", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "auto_time_zone", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "ntp_server", "time.google.com"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "ntp_timeout", "15000"]);

    // 3. Immediately push PC UTC clock so HTTPS works without waiting for a reboot
    let _ = adb_shell(adb_bin, target, &["cmd", "alarm", "set-time", &epoch_ms]);

    "Fixed Wi-Fi Limited Connection (captive_portal=0, DoT=off) & synced clock (NTP=time.google.com)".to_string()
}

/// 1-Click Fix: Disables the 28-minute inactivity sleep popup & repairs Home key / Setup Wizard flags.
pub fn fix_sleep_popup_and_home_key(adb_bin: &Path, target: &str) -> String {
    // 1. Disable 28-minute inactivity timer at both Settings and Package levels (24.1.39 / 25.1.9)
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "inactivity_window_timeout", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "inactivity_status", "false"]);
    let pkg_res = adb_shell(
        adb_bin,
        target,
        &["pm", "disable-user", "--user", "0", "com.jiostb.inactivitytimer"],
    );

    // 2. Repair broken Home key after debloating (user_setup_complete=0 bug on 24.1.39)
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "user_setup_complete", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "device_provisioned", "1"]);

    let pkg_note = if pkg_res.to_ascii_lowercase().contains("disabled") {
        "com.jiostb.inactivitytimer disabled"
    } else {
        "inactivity settings zeroed"
    };
    format!(
        "Fixed 28-min sleep popup ({}) & repaired Home key (user_setup_complete=1)",
        pkg_note
    )
}

// ---------------------------------------------------------------------------
// Rootless `--user 0` Deep Debloat & System App Restore (0% Brick Risk)
// ---------------------------------------------------------------------------
const JIO_ADS_AND_TELEMETRY_PKGS: &[&str] = &[
    "com.jio.stbadservice",
    "com.jio.systemstats",
    "com.rjil.podlogservice",
    "com.jio.smartmemorymanager",
    "com.jio.appoptimizer",
    "com.jio.backgroundscheduler",
    "com.jio.analytics",
    "com.jio.stb.diagnostics",
];

const JIO_BLOATWARE_AND_GAMES_PKGS: &[&str] = &[
    "com.jio.store",
    "com.jiostb.jiogames",
    "com.jio.stb.screensaver",
    "com.jio.media.stb.ondemand",
    "com.jio.jioplay.tv",
    "com.jio.media.jiobeats",
    "com.jio.join",
];

/// Removes non-critical Jio bloatware or telemetry for `user 0` (`pm uninstall -k --user 0`).
/// Protected packages (BT remote, Settings, SDK, TR-069) are strictly skipped.
pub fn debloat_user0_category(adb_bin: &Path, target: &str, category: &str) -> String {
    let pkgs = match category {
        "ads" => JIO_ADS_AND_TELEMETRY_PKGS,
        _ => JIO_BLOATWARE_AND_GAMES_PKGS,
    };
    let mut removed = 0usize;
    for &pkg in pkgs {
        if is_critical_jio_package(pkg) {
            continue;
        }
        let out = adb_shell(adb_bin, target, &["pm", "uninstall", "-k", "--user", "0", pkg]);
        if out.to_ascii_lowercase().contains("success") {
            removed += 1;
        }
    }
    format!(
        "Rootless --user 0 debloat complete: removed {} {} package(s) (0% brick risk, 100% reversible).",
        removed,
        if category == "ads" { "ads/telemetry" } else { "bloatware/games" }
    )
}

/// Restores all `--user 0` uninstalled or disabled Jio system apps (`cmd package install-existing`).
pub fn restore_user0_system_apps(adb_bin: &Path, target: &str) -> String {
    let mut restored = 0usize;
    for &pkg in JIO_ADS_AND_TELEMETRY_PKGS
        .iter()
        .chain(JIO_BLOATWARE_AND_GAMES_PKGS.iter())
        .chain(CRITICAL_JIO_PACKAGES.iter())
    {
        let out1 = adb_shell(adb_bin, target, &["cmd", "package", "install-existing", pkg]);
        let out2 = adb_shell(adb_bin, target, &["pm", "enable", pkg]);
        if out1.to_ascii_lowercase().contains("installed")
            || out2.to_ascii_lowercase().contains("enabled")
        {
            restored += 1;
        }
    }
    format!("Restored {} system package(s) via install-existing.", restored)
}

/// Unblocks carrier remote key hooks (`jio_key_block NONE`) and grants Aurora Store
/// persistent direct APK installation (`REQUEST_INSTALL_PACKAGES allow`).
pub fn configure_rootless_play_permissions(adb_bin: &Path, target: &str) -> String {
    // Unblock carrier remote hooks & disable captive portal / APK verification stalls
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "jio_key_block", "NONE"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "captive_portal_mode", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "package_verifier_enable", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "verifier_verify_adb_installs", "0"]);

    // Ensure stock Android PackageInstaller is enabled (not frozen)
    let _ = adb_shell(adb_bin, target, &["pm", "enable", "com.android.packageinstaller"]);
    let _ = adb_shell(adb_bin, target, &["pm", "enable", "com.google.android.packageinstaller"]);

    // Grant Aurora Store full install, storage & background execution permissions (prevents stuck installs)
    for op in [
        "REQUEST_INSTALL_PACKAGES",
        "MANAGE_EXTERNAL_STORAGE",
        "SYSTEM_ALERT_WINDOW",
        "RUN_IN_BACKGROUND",
        "RUN_ANY_IN_BACKGROUND",
        "WAKE_LOCK",
        "APP_AUTO_START",
    ] {
        let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", "com.aurora.store", op, "allow"]);
    }
    let _ = adb_shell(adb_bin, target, &["pm", "grant", "com.aurora.store", "android.permission.WRITE_EXTERNAL_STORAGE"]);
    let _ = adb_shell(adb_bin, target, &["pm", "grant", "com.aurora.store", "android.permission.READ_EXTERNAL_STORAGE"]);
    let _ = adb_shell(adb_bin, target, &["dumpsys", "deviceidle", "whitelist", "+com.aurora.store"]);
    let _ = adb_shell(adb_bin, target, &["am", "set-standby-bucket", "com.aurora.store", "active"]);

    // Grant Shevery (com.hamondev.shevery) boot auto-start, Watchdog & privileged manager permissions
    let _ = adb_shell(adb_bin, target, &["pm", "grant", "com.hamondev.shevery", "android.permission.WRITE_SECURE_SETTINGS"]);
    for op in [
        "PACKAGE_USAGE_STATS",
        "SYSTEM_ALERT_WINDOW",
        "RUN_IN_BACKGROUND",
        "RUN_ANY_IN_BACKGROUND",
        "WAKE_LOCK",
        "APP_AUTO_START",
    ] {
        let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", "com.hamondev.shevery", op, "allow"]);
    }
    let _ = adb_shell(adb_bin, target, &["dumpsys", "deviceidle", "whitelist", "+com.hamondev.shevery"]);
    let _ = adb_shell(adb_bin, target, &["am", "set-standby-bucket", "com.hamondev.shevery", "active"]);

    // Keep microG services alive in background
    for pkg in ["com.google.android.gms", "com.android.vending"] {
        let _ = adb_shell(adb_bin, target, &["dumpsys", "deviceidle", "whitelist", &format!("+{}", pkg)]);
        let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", pkg, "RUN_ANY_IN_BACKGROUND", "allow"]);
        let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", pkg, "APP_AUTO_START", "allow"]);
    }

    "Granted Aurora Store & Shevery background/install/Doze permissions & cleared jio_key_block (NONE).".to_string()
}

fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("FerroSTB/1.2.0 (AndroidTV)")
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("HTTP GET {} failed: {}", url, e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} from {}", resp.status(), url));
    }
    resp.bytes()
        .map(|b| b.to_vec())
        .map_err(|e| format!("Download read failed: {}", e))
}

fn install_apk_from_url<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    tmp_dir: &Path,
    label: &str,
    url: &str,
    on_progress: &F,
) -> Result<(), String> {
    on_progress(&format!("Downloading {}...", label));
    let bytes = fetch_bytes(url)?;
    let local_apk = tmp_dir.join(format!("{}.apk", label.replace(' ', "_")));
    std::fs::write(&local_apk, &bytes).map_err(|e| e.to_string())?;
    on_progress(&format!("Sideloading {} onto STB...", label));
    let mut cmd = std::process::Command::new(adb_bin);
    cmd.args(["-s", target, "install", "-r", "-g", local_apk.to_str().unwrap_or("")]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = match cmd.output() {
        Ok(o) => format!(
            "{}
{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => return Err(format!("Failed running adb install for {}: {}", label, e)),
    };
    if out.to_ascii_lowercase().contains("success") {
        Ok(())
    } else {
        Err(format!("Failed installing {}: {}", label, out.trim()))
    }
}

/// 1-Click Rootless Google Play Experience (Aurora Store + microG GmsCore + microG Companion)
/// with persistent direct-install appops and key-hook unblock. Zero bootloader unlock required.
pub fn install_rootless_play_experience<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: F,
) -> Result<String, String> {
    let tmp_dir = std::env::temp_dir().join("ferrostb_play_bundle");
    let _ = std::fs::create_dir_all(&tmp_dir);

    // 1. Resolve latest Aurora Store from official F-Droid API
    on_progress("Resolving latest Aurora Store release...");
    let fdroid_raw = fetch_bytes("https://f-droid.org/api/v1/packages/com.aurora.store")?;
    let fdroid_json: serde_json::Value =
        serde_json::from_slice(&fdroid_raw).map_err(|e| format!("F-Droid JSON error: {}", e))?;
    let ver_code = fdroid_json["suggestedVersionCode"]
        .as_u64()
        .ok_or_else(|| "Could not resolve Aurora Store version code".to_string())?;
    let aurora_url = format!("https://f-droid.org/repo/com.aurora.store_{}.apk", ver_code);
    install_apk_from_url(adb_bin, target, &tmp_dir, "Aurora Store", &aurora_url, &on_progress)?;

    // 2. Resolve latest microG GmsCore + Companion (FakeStore) from microg/GmsCore GitHub releases
    on_progress("Resolving latest microG Services (GmsCore & Companion)...");
    let microg_raw = fetch_bytes("https://api.github.com/repos/microg/GmsCore/releases/latest")?;
    let microg_json: serde_json::Value =
        serde_json::from_slice(&microg_raw).map_err(|e| format!("microG JSON error: {}", e))?;
    let assets = microg_json["assets"]
        .as_array()
        .ok_or_else(|| "No assets found in microG release".to_string())?;

    let mut gms_url = None;
    let mut vending_url = None;
    for asset in assets {
        let name = asset["name"].as_str().unwrap_or("");
        let dl = asset["browser_download_url"].as_str().unwrap_or("");
        if name.starts_with("com.google.android.gms-") && name.ends_with(".apk") && !name.contains("-hw") {
            gms_url = Some(dl.to_string());
        } else if name.starts_with("com.android.vending-") && name.ends_with(".apk") && !name.contains("-hw") {
            vending_url = Some(dl.to_string());
        }
    }

    if let Some(url) = gms_url {
        install_apk_from_url(adb_bin, target, &tmp_dir, "microG Services (GmsCore)", &url, &on_progress)?;
    }
    if let Some(url) = vending_url {
        install_apk_from_url(adb_bin, target, &tmp_dir, "microG Companion (FakeStore)", &url, &on_progress)?;
    }

    // 3. Install & start Shevery + grant full Aurora background & silent-install permissions
    on_progress("Configuring Shevery & Aurora Store background silent-install permissions...");
    let shevery_note = match setup_and_start_shevery_for_aurora(adb_bin, target, &on_progress) {
        Ok(msg) => msg,
        Err(_) => configure_rootless_play_permissions(adb_bin, target),
    };
    Ok(format!(
        "Installed Aurora Store + microG + Shevery! {}",
        shevery_note
    ))
}

// ---------------------------------------------------------------------------
// Power Features v1.3: Key Mapper, Auto-Updater, RethinkDNS & Aerial Views
// ---------------------------------------------------------------------------

fn detect_device_abi(adb_bin: &Path, target: &str) -> String {
    let abi = adb_shell(adb_bin, target, &["getprop", "ro.product.cpu.abi"])
        .trim()
        .to_string();
    if abi.is_empty() {
        "armeabi-v7a".to_string()
    } else {
        abi
    }
}

fn resolve_fdroid_latest(pkg_id: &str) -> Result<(u64, String, String), String> {
    let api_url = format!("https://f-droid.org/api/v1/packages/{}", pkg_id);
    let raw = fetch_bytes(&api_url)?;
    let json: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|e| format!("F-Droid JSON error for {}: {}", pkg_id, e))?;
    let ver_code = json["suggestedVersionCode"]
        .as_u64()
        .ok_or_else(|| format!("No suggestedVersionCode for {}", pkg_id))?;
    let mut ver_name = ver_code.to_string();
    if let Some(pkgs) = json["packages"].as_array() {
        for entry in pkgs {
            if entry["versionCode"].as_u64() == Some(ver_code) {
                if let Some(vn) = entry["versionName"].as_str() {
                    ver_name = vn.to_string();
                }
                break;
            }
        }
    }
    let dl_url = format!("https://f-droid.org/repo/{}_{}.apk", pkg_id, ver_code);
    Ok((ver_code, ver_name, dl_url))
}

fn resolve_github_latest_apk(repo: &str, preferred_abi: &str) -> Result<(String, String), String> {
    let api_url = format!("https://api.github.com/repos/{}/releases/latest", repo);
    let raw = fetch_bytes(&api_url)?;
    let json: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|e| format!("GitHub API error for {}: {}", repo, e))?;
    let tag = json["tag_name"].as_str().unwrap_or("latest").trim_start_matches('v').to_string();
    let assets = json["assets"]
        .as_array()
        .ok_or_else(|| format!("No release assets in {}", repo))?;

    let is_arm64 = preferred_abi.contains("arm64-v8a");
    let mut best_url: Option<String> = None;
    let mut fallback_url: Option<String> = None;

    for a in assets {
        let name = a["name"].as_str().unwrap_or("");
        let dl = a["browser_download_url"].as_str().unwrap_or("");
        if !name.ends_with(".apk") || dl.is_empty() {
            continue;
        }
        let low = name.to_ascii_lowercase();
        if is_arm64 && low.contains("arm64") {
            best_url = Some(dl.to_string());
            break;
        } else if !is_arm64 && (low.contains("armeabi-v7a") || low.contains("arm32") || low.contains("armv7")) {
            best_url = Some(dl.to_string());
            break;
        } else if !low.contains("x86") && !low.contains("arm64") && !low.contains("armeabi") {
            fallback_url = Some(dl.to_string());
        } else if fallback_url.is_none() && !low.contains("x86") {
            fallback_url = Some(dl.to_string());
        }
    }

    best_url
        .or(fallback_url)
        .map(|u| (tag, u))
        .ok_or_else(|| format!("No compatible ARM .apk asset found in {}", repo))
}

fn get_installed_version_code(adb_bin: &Path, target: &str, pkg_id: &str) -> Option<u64> {
    let dump = adb_shell(adb_bin, target, &["dumpsys", "package", pkg_id]);
    for line in dump.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("versionCode=") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(vc) = digits.parse::<u64>() {
                return Some(vc);
            }
        }
    }
    None
}

/// 1. Hardware Remote Button Remapper: Installs FOSS Key Mapper, unblocks Jio key hooks,
/// enables Key Mapper's Accessibility Service over ADB, and launches it on the TV.
pub fn setup_key_mapper_on_stb<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: F,
) -> Result<String, String> {
    let pkg = "io.github.sds100.keymapper";
    let tmp_dir = std::env::temp_dir().join("ferrostb_power_tools");
    let _ = std::fs::create_dir_all(&tmp_dir);

    on_progress("Resolving latest FOSS Key Mapper from F-Droid...");
    let (_, ver_name, dl_url) = resolve_fdroid_latest(pkg)?;
    install_apk_from_url(
        adb_bin,
        target,
        &tmp_dir,
        &format!("Key Mapper v{}", ver_name),
        &dl_url,
        &on_progress,
    )?;

    on_progress("Unblocking Jio key hooks & enabling Key Mapper Accessibility Service...");
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "jio_key_block", "NONE"]);
    let _ = adb_shell(
        adb_bin,
        target,
        &["pm", "grant", pkg, "android.permission.WRITE_SECURE_SETTINGS"],
    );
    let _ = adb_shell(
        adb_bin,
        target,
        &["cmd", "appops", "set", pkg, "SYSTEM_ALERT_WINDOW", "allow"],
    );

    // Append Key Mapper Accessibility Service safely without clobbering existing services
    let _ = adb_shell(adb_bin, target, &["dumpsys", "deviceidle", "whitelist", "+io.github.sds100.keymapper"]);
    let km_dump = adb_shell(adb_bin, target, &["dumpsys", "package", pkg]);
    let svc_component = if km_dump.contains("accessibility.MyAccessibilityService") {
        "io.github.sds100.keymapper/io.github.sds100.keymapper.accessibility.MyAccessibilityService"
    } else {
        "io.github.sds100.keymapper/io.github.sds100.keymapper.service.MyAccessibilityService"
    };
    let existing = adb_shell(
        adb_bin,
        target,
        &["settings", "get", "secure", "enabled_accessibility_services"],
    )
    .trim()
    .to_string();
    let new_services = if existing.is_empty() || existing == "null" {
        svc_component.to_string()
    } else if existing.contains(svc_component) {
        existing
    } else {
        format!("{}:{}", existing, svc_component)
    };
    let _ = adb_shell(
        adb_bin,
        target,
        &["settings", "put", "secure", "enabled_accessibility_services", &new_services],
    );
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "accessibility_enabled", "1"]);
    let _ = adb_shell(
        adb_bin,
        target,
        &["monkey", "-p", pkg, "-c", "android.intent.category.LAUNCHER", "1"],
    );

    Ok("Key Mapper installed & Accessibility Service enabled! Press '+' on TV to remap JioTV/Hotstar/Voice keys.".to_string())
}

/// 2. Rootless Local VPN AdBlock via RethinkDNS (works without broken cold-boot DoT TLS).
pub fn setup_rethinkdns_on_stb<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: F,
) -> Result<String, String> {
    let abi = detect_device_abi(adb_bin, target);
    let tmp_dir = std::env::temp_dir().join("ferrostb_power_tools");
    let _ = std::fs::create_dir_all(&tmp_dir);

    on_progress("Resolving latest RethinkDNS APK...");
    let (pkg_id, ver_label, dl_url) = match resolve_github_latest_apk("celzero/rethink-app", &abi) {
        Ok((tag, url)) => ("com.celzero.bravedns", format!("RethinkDNS v{}", tag), url),
        Err(_) => {
            let (_, vn, url) = resolve_fdroid_latest("com.celzero.bravedns")?;
            ("com.celzero.bravedns", format!("RethinkDNS v{}", vn), url)
        }
    };

    install_apk_from_url(adb_bin, target, &tmp_dir, &ver_label, &dl_url, &on_progress)?;

    on_progress("Granting persistent VPN & auto-start permissions...");
    let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", pkg_id, "ACTIVATE_VPN", "allow"]);
    let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", pkg_id, "APP_AUTO_START", "allow"]);
    let _ = adb_shell(
        adb_bin,
        target,
        &["monkey", "-p", pkg_id, "-c", "android.intent.category.LAUNCHER", "1"],
    );

    Ok("RethinkDNS installed & VPN permission granted! Tap Start on TV for cold-boot-safe AdBlock & WireGuard.".to_string())
}

/// 3. 4K Apple TV-Style Aerial Screensaver via Aerial Views.
pub fn setup_aerial_views_on_stb<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: F,
) -> Result<String, String> {
    let pkg_id = "com.neilturner.aerialviews";
    let abi = detect_device_abi(adb_bin, target);
    let tmp_dir = std::env::temp_dir().join("ferrostb_power_tools");
    let _ = std::fs::create_dir_all(&tmp_dir);

    on_progress("Resolving latest Aerial Views 4K Screensaver...");
    let (tag, dl_url) = resolve_github_latest_apk("theothernt/AerialViews", &abi)?;
    install_apk_from_url(
        adb_bin,
        target,
        &tmp_dir,
        &format!("Aerial Views v{}", tag),
        &dl_url,
        &on_progress,
    )?;

    on_progress("Setting Aerial Views as active Android TV Daydream screensaver...");
    let dream_component = "com.neilturner.aerialviews/com.neilturner.aerialviews.ui.screensaver.DreamActivity";
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "screensaver_enabled", "1"]);
    let _ = adb_shell(
        adb_bin,
        target,
        &["settings", "put", "secure", "screensaver_components", dream_component],
    );
    let _ = adb_shell(
        adb_bin,
        target,
        &["settings", "put", "secure", "screensaver_default_component", dream_component],
    );
    let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", pkg_id, "APP_AUTO_START", "allow"]);
    let _ = adb_shell(adb_bin, target, &["cmd", "appops", "set", pkg_id, "SYSTEM_ALERT_WINDOW", "allow"]);
    let _ = adb_shell(adb_bin, target, &["cmd", "dreams", "start-dreaming"]);
    let _ = adb_shell(adb_bin, target, &["am", "start", "-n", "com.neilturner.aerialviews/.ui.screensaver.TestActivity"]);

    Ok("4K Aerial Views screensaver enabled & preview started!".to_string())
}

/// 4. Auto-Updater Daemon: Checks installed 3rd-party apps on the STB against F-Droid & GitHub
/// and updates outdated packages in one click.
pub fn sync_all_sideloaded_apps<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: F,
) -> Result<String, String> {
    let installed_raw = adb_shell(adb_bin, target, &["pm", "list", "packages", "-3"]);
    let mut installed_pkgs = Vec::new();
    for line in installed_raw.lines() {
        if let Some(pkg) = line.trim().strip_prefix("package:") {
            installed_pkgs.push(pkg.trim().to_string());
        }
    }
    if installed_pkgs.is_empty() {
        return Ok("No 3rd-party sideloaded packages found on STB.".to_string());
    }

    let abi = detect_device_abi(adb_bin, target);
    let tmp_dir = std::env::temp_dir().join("ferrostb_auto_updater");
    let _ = std::fs::create_dir_all(&tmp_dir);

    // Tracked F-Droid packages (exact versionCode comparison)
    let fdroid_catalog: &[(&str, &str)] = &[
        ("com.aurora.store", "Aurora Store"),
        ("org.fdroid.fdroid", "F-Droid"),
        ("org.courville.nova", "Nova Video Player"),
        ("org.localsend.localsend_app", "LocalSend"),
        ("org.schabi.newpipe", "NewPipe"),
        ("io.github.sds100.keymapper", "Key Mapper"),
        ("com.celzero.bravedns", "RethinkDNS"),
        ("org.videolan.vlc", "VLC for Android"),
    ];

    let mut checked = 0usize;
    let mut updated = 0usize;

    for &(pkg_id, label) in fdroid_catalog {
        if !installed_pkgs.iter().any(|p| p == pkg_id) {
            continue;
        }
        checked += 1;
        on_progress(&format!("Checking {} for updates...", label));
        let Some(local_vc) = get_installed_version_code(adb_bin, target, pkg_id) else {
            continue;
        };
        if let Ok((remote_vc, remote_vn, dl_url)) = resolve_fdroid_latest(pkg_id) {
            if remote_vc > local_vc {
                if install_apk_from_url(
                    adb_bin,
                    target,
                    &tmp_dir,
                    &format!("{} v{}", label, remote_vn),
                    &dl_url,
                    &on_progress,
                )
                .is_ok()
                {
                    updated += 1;
                }
            }
        }
    }

    // Tracked GitHub-only TV apps (SmartTube, Aerial Views, Projectivy)
    let github_catalog: &[(&str, &str, &str)] = &[
        ("com.teamsmart.videomanager.tv", "SmartTube", "yuliskov/SmartTube"),
        ("com.neilturner.aerialviews", "Aerial Views", "theothernt/AerialViews"),
        ("spocky.xlauncher", "Projectivy Launcher", "spocky/miproja1"),
    ];

    for &(pkg_id, label, repo) in github_catalog {
        if !installed_pkgs.iter().any(|p| p == pkg_id) {
            continue;
        }
        checked += 1;
        on_progress(&format!("Checking {} ({}) for updates...", label, repo));
        let dump = adb_shell(adb_bin, target, &["dumpsys", "package", pkg_id]);
        let local_vn = dump
            .lines()
            .find_map(|l| l.trim().strip_prefix("versionName="))
            .unwrap_or("")
            .trim()
            .to_string();

        if let Ok((remote_tag, dl_url)) = resolve_github_latest_apk(repo, &abi) {
            if !local_vn.is_empty() && !remote_tag.contains(&local_vn) && !local_vn.contains(&remote_tag) {
                if install_apk_from_url(
                    adb_bin,
                    target,
                    &tmp_dir,
                    &format!("{} v{}", label, remote_tag),
                    &dl_url,
                    &on_progress,
                )
                .is_ok()
                {
                    updated += 1;
                }
            }
        }
    }

    Ok(format!(
        "App Sync complete: checked {} tracked app(s), updated {} package(s).",
        checked, updated
    ))
}

// ---------------------------------------------------------------------------
// Rootless Performance, eMMC Maintenance, HDMI-CEC, Audio & RAM Suite (v1.4)
// ---------------------------------------------------------------------------

/// Purges all app caches (`pm trim-caches 4096G`) and runs eMMC NAND trim (`sm fstrim`).
pub fn run_emmc_cache_maintenance(adb_bin: &Path, target: &str) -> String {
    let _ = adb_shell(adb_bin, target, &["pm", "trim-caches", "4096G"]);
    let trim_out = adb_shell(adb_bin, target, &["sm", "fstrim"]);
    if trim_out.to_ascii_lowercase().contains("error") || trim_out.to_ascii_lowercase().contains("exception") {
        format!("Caches purged (pm trim-caches). fstrim note: {}", trim_out.trim())
    } else {
        "eMMC Maintenance complete: app caches purged & NAND fstrim finished.".to_string()
    }
}

/// Compiles hot code paths (`speed-profile`) for sideloaded 3rd-party apps only (safe for 8 GB eMMC).
pub fn optimize_third_party_apps_art<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: F,
) -> String {
    let raw = adb_shell(adb_bin, target, &["pm", "list", "packages", "-3"]);
    let pkgs: Vec<String> = raw
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:").map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .collect();
    if pkgs.is_empty() {
        return "No 3rd-party apps found to optimize.".to_string();
    }
    let total = pkgs.len();
    let mut ok_count = 0usize;
    for (idx, pkg) in pkgs.iter().enumerate() {
        on_progress(&format!("ART speed-profile ({}/{}): {}", idx + 1, total, pkg));
        let out = adb_shell(adb_bin, target, &["cmd", "package", "compile", "-m", "speed-profile", pkg]);
        if out.to_ascii_lowercase().contains("success") {
            ok_count += 1;
        }
    }
    format!("ART Optimization complete: compiled {}/{} sideloaded app(s) with speed-profile.", ok_count, total)
}

/// Applies Zero-Sleep Wi-Fi policy, disables background Wi-Fi/BLE scans & caps AOSP crash-log churn.
pub fn apply_zero_sleep_wifi_and_log_cut(adb_bin: &Path, target: &str) -> String {
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "wifi_sleep_policy", "2"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "wifi_scan_always_enabled", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "ble_scan_always_enabled", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "activity_starts_logging_enabled", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "send_action_app_error", "0"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "dropbox_max_files", "1"]);
    "Applied Zero-Sleep Wi-Fi, disabled background Wi-Fi/BLE scans & capped dropbox logs to 1.".to_string()
}

/// Sets D-Pad long-press responsiveness (300ms snappy vs 500ms stock).
pub fn set_dpad_long_press_ms(adb_bin: &Path, target: &str, ms: u32) -> String {
    let val = ms.to_string();
    let _ = adb_shell(adb_bin, target, &["settings", "put", "secure", "long_press_timeout", &val]);
    format!("D-Pad long-press delay set to {} ms.", ms)
}

/// Enables HDMI-CEC One-Touch Play, TV remote passthrough & auto device power sync.
pub fn enable_hdmi_cec(adb_bin: &Path, target: &str) -> String {
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "hdmi_control_enabled", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "hdmi_control_auto_device_off_enabled", "1"]);
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "hdmi_control_auto_wakeup_enabled", "1"]);
    "HDMI-CEC enabled (One-Touch Play, Auto Wakeup & TV Remote Control active).".to_string()
}

/// Sets Android TV Encoded Surround Sound output mode:
///   "auto"     -> 0 (Auto)
///   "stereo"   -> 1 (Never / Force Stereo PCM for older TVs)
///   "surround" -> 3 (Manual + AC3/EAC3/DTS/TrueHD/Atmos formats 5,6,7,8,14,17,18)
pub fn set_audio_passthrough_mode(adb_bin: &Path, target: &str, mode: &str) -> String {
    match mode {
        "stereo" => {
            let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "encoded_surround_output", "1"]);
            "Audio output set to Force Stereo PCM (mode=1) for maximum TV compatibility.".to_string()
        }
        "surround" => {
            let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "encoded_surround_output", "3"]);
            let _ = adb_shell(
                adb_bin,
                target,
                &["settings", "put", "global", "encoded_surround_output_enabled_formats", "5,6,7,8,14,17,18"],
            );
            "Audio output set to Manual Surround Passthrough (Dolby/DTS/Atmos formats enabled).".to_string()
        }
        _ => {
            let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "encoded_surround_output", "0"]);
            "Audio output restored to Auto (mode=0).".to_string()
        }
    }
}

/// Flushes all idle cached background apps (`am kill-all`) before heavy 4K streaming.
pub fn flush_ram_for_4k(adb_bin: &Path, target: &str) -> String {
    let _ = adb_shell(adb_bin, target, &["am", "kill-all"]);
    "4K RAM Flush complete: cleared all idle background processes (am kill-all).".to_string()
}

/// Toggles Android 11 native Cached Apps Freezer (`enabled` vs `default`, takes effect on reboot).
pub fn set_cached_apps_freezer(adb_bin: &Path, target: &str, enabled: bool) -> String {
    let val = if enabled { "enabled" } else { "default" };
    let _ = adb_shell(adb_bin, target, &["settings", "put", "global", "cached_apps_freezer", val]);
    let status = adb_shell(adb_bin, target, &["dumpsys", "activity"]);
    let active_note = if status.contains("use_freezer=true") {
        " (kernel cgroup freezer active)"
    } else {
        " (reboot STB to apply)"
    };
    format!("Android 11 Cached Apps Freezer set to '{}'{}", val, active_note)
}

/// Sets cached background process limit (`max_cached_processes=4`) or restores stock Android default.
pub fn set_cached_process_cap(adb_bin: &Path, target: &str, cap_to_four: bool) -> String {
    if cap_to_four {
        let _ = adb_shell(
            adb_bin,
            target,
            &["settings", "put", "global", "activity_manager_constants", "max_cached_processes=4"],
        );
        "Cached process limit set to 4 (keeps launcher warm while freeing RAM).".to_string()
    } else {
        let _ = adb_shell(adb_bin, target, &["settings", "delete", "global", "activity_manager_constants"]);
        "Restored stock Android activity_manager_constants defaults.".to_string()
    }
}

/// Rootless `--user 0` removal of safe non-essential daemons (Clock + Calendar ~120 MB RSS)
/// or opt-in preinstalled Netflix daemons (~140 MB RSS).
pub fn debloat_ram_target(adb_bin: &Path, target: &str, group: &str) -> String {
    let (label, pkgs): (&str, &[&str]) = match group {
        "netflix" => (
            "preinstalled Netflix daemons",
            &["com.netflix.ninja", "com.netflix.partnertoken"],
        ),
        _ => (
            "DeskClock & Calendar providers",
            &["com.android.deskclock", "com.android.providers.calendar"],
        ),
    };
    let mut removed = 0usize;
    for &pkg in pkgs {
        if is_critical_jio_package(pkg) {
            continue;
        }
        let out = adb_shell(adb_bin, target, &["pm", "uninstall", "-k", "--user", "0", pkg]);
        if out.to_ascii_lowercase().contains("success") {
            removed += 1;
        }
    }
    format!("Unbound {}/{} {} for user 0 (reversible via Restore All System Apps).", removed, pkgs.len(), label)
}

/// Installs Shevery (`com.hamondev.shevery`, HmnDev-Tech/shevery) if absent, removes any
/// conflicting upstream Shizuku package (`moe.shizuku.privileged.api`) to avoid provider
/// authority collisions, grants Aurora Store + Shevery full background/Doze/boot permissions,
/// and starts Shevery's native `libshizuku.so` ADB daemon.
pub fn setup_and_start_shevery_for_aurora<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: &F,
) -> Result<String, String> {
    let shevery_pkg = "com.hamondev.shevery";
    let tmp_dir = std::env::temp_dir().join("ferrostb_play_bundle");
    let _ = std::fs::create_dir_all(&tmp_dir);

    // 1. Install Shevery from HmnDev-Tech/shevery GitHub releases if not already installed
    let existing = adb_shell(adb_bin, target, &["pm", "path", shevery_pkg]);
    if !existing.contains("package:") {
        // Avoid INSTALL_FAILED_CONFLICTING_PROVIDER if upstream Shizuku is installed
        let old_shizuku = adb_shell(adb_bin, target, &["pm", "path", "moe.shizuku.privileged.api"]);
        if old_shizuku.contains("package:") {
            on_progress("Removing conflicting upstream Shizuku before installing Shevery...");
            let _ = adb_shell(adb_bin, target, &["pm", "uninstall", "moe.shizuku.privileged.api"]);
        }

        on_progress("Downloading latest official Shevery (HmnDev-Tech/shevery)...");
        let raw = fetch_bytes("https://api.github.com/repos/HmnDev-Tech/shevery/releases/latest")?;
        let json: serde_json::Value =
            serde_json::from_slice(&raw).map_err(|e| format!("Shevery GitHub JSON error: {}", e))?;
        let assets = json["assets"]
            .as_array()
            .ok_or_else(|| "No release assets in HmnDev-Tech/shevery".to_string())?;
        let mut release_url = None;
        let mut fallback_url = None;
        for a in assets {
            let name = a["name"].as_str().unwrap_or("");
            let dl = a["browser_download_url"].as_str().unwrap_or("");
            let low = name.to_ascii_lowercase();
            if !low.ends_with(".apk") || dl.is_empty() || low.contains("stub") || low.contains("stealth") {
                continue;
            }
            if low.contains("release") || !low.contains("debug") {
                release_url = Some(dl.to_string());
                break;
            }
            if fallback_url.is_none() {
                fallback_url = Some(dl.to_string());
            }
        }
        let url = release_url
            .or(fallback_url)
            .ok_or_else(|| "Could not locate Shevery release .apk".to_string())?;
        install_apk_from_url(adb_bin, target, &tmp_dir, "Shevery", &url, on_progress)?;
    }

    // 2. Grant Aurora Store + Shevery full background, Doze whitelist, WRITE_SECURE_SETTINGS & install permissions
    on_progress("Granting Aurora Store & Shevery background, Doze & install permissions...");
    let _ = configure_rootless_play_permissions(adb_bin, target);

    // 3. Start Shevery's native starter over ADB (`libshizuku.so` inside com.hamondev.shevery, with start.sh fallback)
    on_progress("Starting Shevery ADB daemon for silent background Aurora installs...");
    let start_cmd = "p=$(pm path com.hamondev.shevery | head -n 1); p=${p#package:}; d=$(dirname \"$p\"); b=$(ls \"$d\"/lib/*/libshizuku.so 2>/dev/null | head -n 1); if [ -n \"$b\" ]; then \"$b\"; elif [ -f /sdcard/Android/data/com.hamondev.shevery/start.sh ]; then sh /sdcard/Android/data/com.hamondev.shevery/start.sh; else echo SHEVERY_STARTER_NOT_FOUND; fi";
    let start_out = adb_shell(adb_bin, target, &["sh", "-c", start_cmd]);

    // 4. Restart Aurora Store cleanly so it picks up the background permissions & live Shevery binder
    let _ = adb_shell(adb_bin, target, &["am", "force-stop", "com.aurora.store"]);

    if start_out.contains("SHEVERY_STARTER_NOT_FOUND") {
        return Err("Shevery is installed, but its starter binary was not found. Open Shevery once on TV then click Fix Aurora + Start Shevery again.".to_string());
    }

    Ok("Shevery daemon started & Aurora Store background permissions granted! Tip: in Shevery Settings enable 'Compatibility Stubs' so Aurora detects 'Shizuku Installer' cleanly.".to_string())
}

/// Scans Aurora Store's on-device download directories and installs any downloaded APK or
/// split-APK bundle directly via Android's `pm install-create/write/commit` over ADB.
/// Bypassing JioOS's hanging PackageInstaller UI also surfaces exact errors like
/// `INSTALL_FAILED_UPDATE_INCOMPATIBLE` (e.g. OEM-signed preinstalled Netflix or Chromecast).
pub fn install_aurora_downloads_via_adb<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    on_progress: &F,
) -> Result<String, String> {
    on_progress("Scanning Aurora Store downloads folder on Jio STB...");
    let find_cmd = r#"for d in /sdcard/Android/data/com.aurora.store/files/Downloads /sdcard/Download/Aurora /sdcard/Download; do [ -d "$d" ] && find "$d" -maxdepth 4 -type f -name '*.apk' 2>/dev/null; done"#;
    let found = adb_shell(adb_bin, target, &["sh", "-c", find_cmd]);

    let mut by_dir: std::collections::BTreeMap<String, Vec<String>> = std::collections::BTreeMap::new();
    for line in found.lines() {
        let p = line.trim();
        if !p.ends_with(".apk") || !p.starts_with('/') {
            continue;
        }
        if let Some(idx) = p.rfind('/') {
            let dir = p[..idx].to_string();
            by_dir.entry(dir).or_default().push(p.to_string());
        }
    }

    if by_dir.is_empty() {
        return Err("No downloaded .apk files found in Aurora Store's Downloads folder. Tap Install in Aurora first so it downloads the files, then click this button.".to_string());
    }

    let mut installed = 0usize;
    let mut errors: Vec<String> = Vec::new();

    for (dir, apks) in by_dir {
        let folder_name = dir.rsplit('/').next().unwrap_or("app");
        on_progress(&format!("Installing {} ({} APK split(s)) via ADB pm...", folder_name, apks.len()));

        // Run an atomic pm install-create -> write -> commit session right on the STB
        let mut script = String::from("set -e; sid=$(pm install-create -r -d -g | sed -n 's/.*\\[\\([0-9]*\\)\\].*/\\1/p'); [ -n \"$sid\" ] || { echo 'ERR:pm install-create failed'; exit 1; }; ");
        for (i, apk) in apks.iter().enumerate() {
            let safe_apk = apk.replace('\'', "'\\''");
            script.push_str(&format!(
                "sz=$(wc -c < '{}'); pm install-write -S \"$sz\" \"$sid\" \"split_{}.apk\" '{}' >/dev/null; ",
                safe_apk, i, safe_apk
            ));
        }
        script.push_str("pm install-commit \"$sid\"");

        let out = adb_shell(adb_bin, target, &["sh", "-c", &script]);
        if out.to_ascii_lowercase().contains("success") {
            installed += 1;
        } else {
            let reason = out.trim();
            if reason.contains("UPDATE_INCOMPATIBLE") || reason.contains("INCONSISTENT_CERTIFICATES") {
                errors.push(format!("{}: blocked by Android signature mismatch (preinstalled OEM system app like Netflix/Chromecast cannot be overwritten without root)", folder_name));
            } else {
                errors.push(format!("{}: {}", folder_name, if reason.is_empty() { "install failed" } else { reason }));
            }
        }
    }

    if installed > 0 && errors.is_empty() {
        Ok(format!("Installed {} Aurora Store app bundle(s) cleanly via ADB!", installed))
    } else if installed > 0 {
        Ok(format!("Installed {} app(s). Skipped/failed: {}", installed, errors.join(" | ")))
    } else {
        Err(errors.join(" | "))
    }
}
