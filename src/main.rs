#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod scrcpy;
mod telemetry;
mod assets;
mod captive;
mod cwmp;
mod dns;
mod logger;
mod ntp;
mod provisioner;
mod store;

use anyhow::Result;
use cwmp::StbFamily;
use logger::AppState;
use slint::{
    CloseRequestResponse, ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer,
    SharedString, Timer, TimerMode, VecModel, Weak,
};
use std::path::PathBuf;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

slint::include_modules!();

#[cfg(target_os = "windows")]
fn init_windows_utf8_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn SetConsoleOutputCP(wCodePageID: u32) -> i32;
        fn SetConsoleCP(wCodePageID: u32) -> i32;
    }
    // Ensure UTF-8 output so Windows console / copied logs never show mojibake
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
    }
}

fn copy_to_clipboard(text: &str) {
    #[cfg(target_os = "windows")]
    {
        use std::io::Write;
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        if let Ok(mut child) = Command::new("clip")
            .creation_flags(0x0800_0000)
            .stdin(Stdio::piped())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        for (bin, args) in [("pbcopy", &[][..]), ("wl-copy", &[][..]), ("xclip", &["-selection", "clipboard"][..])] {
            if let Ok(mut child) = Command::new(bin).args(args).stdin(Stdio::piped()).spawn() {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = child.wait();
                break;
            }
        }
    }
}

fn show_toast(ui_weak: &Weak<MainWindow>, msg: impl Into<String>) {
    let text = msg.into();
    let _ = ui_weak.upgrade_in_event_loop(move |ui| {
        ui.set_toast_message(text.into());
        ui.set_toast_visible(true);
    });
}

fn parse_ip_from_label(label: &str) -> String {
    label
        .split_whitespace()
        .next()
        .unwrap_or(label)
        .trim()
        .to_string()
}

fn populate_lan_ips(ui: &MainWindow, state: &Arc<AppState>) {
    let entries = provisioner::list_lan_ipv4s();
    let mut labels: Vec<SharedString> = entries
        .iter()
        .map(|(name, ip)| SharedString::from(format!("{}  ({})", ip, name)))
        .collect();

    if labels.is_empty() {
        let fallback = provisioner::detect_host_ipv4()
            .map(|ip| ip.to_string())
            .unwrap_or_else(|_| "Unknown".to_string());
        labels.push(SharedString::from(fallback.clone()));
        state.set_host_ip(fallback.clone());
        ui.set_host_ip(fallback.clone().into());
        ui.set_selected_lan_ip(fallback.into());
    } else {
        let best_ip = entries[0].1.to_string();
        state.set_host_ip(best_ip.clone());
        ui.set_host_ip(best_ip.into());
        ui.set_selected_lan_ip(labels[0].clone());
    }

    let snap = state.snapshot();
    ui.set_prescribed_stb_ip(snap.prescribed_stb_ip.into());
    ui.set_prescribed_gateway(snap.prescribed_gateway.into());
    ui.set_lan_ip_options(ModelRc::new(VecModel::from(labels)));
}

type IconCache = HashMap<String, (Vec<u8>, u32, u32)>;

fn apply_store_filter(ui: &MainWindow, entries: &[store::StoreEntry], icons: &IconCache) {
    let src_filter = ui.get_store_source_filter();
    let items: Vec<StoreItem> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| match src_filter {
            1 => e.source == "Aurora / Play",
            2 => e.source == "Obtainium",
            3 => e.source == "F-Droid",
            _ => true,
        })
        .map(|(idx, e)| {
            let (has_icon, icon) = if let Some((raw, w, h)) = icons.get(&e.icon_url) {
                let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(raw, *w, *h);
                (true, Image::from_rgba8(buf))
            } else {
                (false, Image::default())
            };
            StoreItem {
                index: idx as i32,
                name: e.name.clone().into(),
                pkg_id: e.pkg_id.clone().into(),
                version: e.version.clone().into(),
                source: e.source.clone().into(),
                summary: e.summary.clone().into(),
                initials: e.initials.clone().into(),
                has_icon,
                icon,
                form_factor: store::classify_tv_form_factor(&e.pkg_id, &e.name, &e.summary).0.into(),
                is_tv: store::classify_tv_form_factor(&e.pkg_id, &e.name, &e.summary).1,
            }
        })
        .collect();
    ui.set_store_results(ModelRc::new(VecModel::from(items)));
}

fn spawn_icon_loaders(
    rt: &Arc<tokio::runtime::Runtime>,
    entries: &[store::StoreEntry],
    store_cache: &Arc<Mutex<Vec<store::StoreEntry>>>,
    icon_cache: &Arc<Mutex<IconCache>>,
    search_gen: &Arc<AtomicU64>,
    gen_id: u64,
    ui_weak: &Weak<MainWindow>,
) {
    for entry in entries {
        let url = entry.icon_url.clone();
        if url.is_empty() {
            continue;
        }
        if let Ok(ic) = icon_cache.lock() {
            if ic.contains_key(&url) {
                continue;
            }
        }
        let s_cache = store_cache.clone();
        let i_cache = icon_cache.clone();
        let gen_ref = search_gen.clone();
        let weak = ui_weak.clone();

        rt.spawn(async move {
            let Some(rgba) = store::fetch_icon_rgba(&url).await else {
                return;
            };
            if let Ok(mut ic) = i_cache.lock() {
                ic.insert(url, rgba);
            }
            if gen_ref.load(Ordering::SeqCst) != gen_id {
                return;
            }
            let _ = weak.upgrade_in_event_loop(move |u| {
                if let (Ok(list), Ok(ic)) = (s_cache.lock(), i_cache.lock()) {
                    apply_store_filter(&u, &list, &ic);
                }
            });
        });
    }
}

fn apply_package_filter(ui: &MainWindow, all_pkgs: &[adb::PackageEntry]) {
    let tab = ui.get_app_filter_tab();
    let query = ui.get_pkg_search().to_string().trim().to_ascii_lowercase();

    let items: Vec<PackageItem> = all_pkgs
        .iter()
        .filter(|p| {
            if !query.is_empty() && !p.name.to_ascii_lowercase().contains(&query) {
                return false;
            }
            match tab {
                1 => p.category == "user" && p.status == "active",
                2 => p.status != "active",
                3 => p.category == "bloat",
                _ => p.status == "active" && !p.protected,
            }
        })
        .map(|p| PackageItem {
            name: p.name.clone().into(),
            category: p.category.clone().into(),
            status: p.status.clone().into(),
            is_active: p.status == "active",
        })
        .collect();

    ui.set_filtered_packages(ModelRc::new(VecModel::from(items)));
}

fn trigger_refresh_packages(
    rt: &Arc<tokio::runtime::Runtime>,
    state: &Arc<AppState>,
    pkgs_cache: &Arc<Mutex<Vec<adb::PackageEntry>>>,
    ui_weak: &Weak<MainWindow>,
) {
    let Some(target) = state.active_target() else {
        return;
    };

    let cache = pkgs_cache.clone();
    let weak = ui_weak.clone();
    rt.spawn_blocking(move || {
        let list = assets::extract_adb_only()
            .ok()
            .map(|dir| adb::list_packages(&assets::adb_bin_path(&dir), &target))
            .unwrap_or_default();
        let count = list.len() as i32;
        if let Ok(mut guard) = cache.lock() {
            *guard = list.clone();
        }
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.set_app_count(count);
            apply_package_filter(&ui, &list);
        });
    });
}

fn main() -> Result<()> {
    #[cfg(target_os = "windows")]
    init_windows_utf8_console();

    let rt = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?,
    );

    let runtime_dir = assets::extract_runtime_assets()?;
    let adb_bin = assets::adb_bin_path(&runtime_dir);
    let host_ip = provisioner::detect_host_ipv4()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "Unknown".to_string());

    let (jhs_ready, jhs_src) = match assets::load_jhs_forged_chain() {
        Some((_, src)) => (true, src),
        None => (false, "Missing forged_chain.pem".to_string()),
    };

    let auto_target = adb::auto_detect_connected_stb(&adb_bin);
    let state = Arc::new(AppState::new(
        host_ip.clone(),
        jhs_ready,
        jhs_src.clone(),
        auto_target.clone(),
    ));
    let pkgs_cache: Arc<Mutex<Vec<adb::PackageEntry>>> = Arc::new(Mutex::new(Vec::new()));
    let initial_store = store::curated_tv_essentials();
    let store_cache: Arc<Mutex<Vec<store::StoreEntry>>> =
        Arc::new(Mutex::new(initial_store.clone()));
    let icon_cache: Arc<Mutex<IconCache>> = Arc::new(Mutex::new(HashMap::new()));
    let search_gen = Arc::new(AtomicU64::new(1));

    let ui = MainWindow::new()?;
    ui.set_app_version(format!("v{} · Native Suite", env!("CARGO_PKG_VERSION")).into());
    populate_lan_ips(&ui, &state);
    ui.set_jhs_cert_ready(jhs_ready);
    ui.set_jhs_cert_source(jhs_src.into());
    if let (Ok(list), Ok(ic)) = (store_cache.lock(), icon_cache.lock()) {
        apply_store_filter(&ui, &list, &ic);
    }
    spawn_icon_loaders(&rt, &initial_store, &store_cache, &icon_cache, &search_gen, 1, &ui.as_weak());
    if let Some(ref t) = auto_target {
        ui.set_stb_connected(true);
        ui.set_active_target(t.clone().into());
        ui.set_stb_ip_input(t.split(':').next().unwrap_or(t).into());
    }

    // Window close cleanup
    {
        let st = state.clone();
        ui.window().on_close_requested(move || {
            st.stop_provision();
            provisioner::cleanup_firewall_and_services();
            CloseRequestResponse::HideWindow
        });
    }

    // LAN IPv4 Selection, Refresh & Copy Prescribed Network
    {
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_select_lan_ip(move |label| {
            let ip = parse_ip_from_label(&label);
            st.set_host_ip(ip.clone());
            let snap = st.snapshot();
            if let Some(u) = weak.upgrade() {
                u.set_host_ip(ip.clone().into());
                u.set_prescribed_stb_ip(snap.prescribed_stb_ip.into());
                u.set_prescribed_gateway(snap.prescribed_gateway.into());
                u.set_toast_message(format!("Active Host LAN IP set to {}", ip).into());
                u.set_toast_visible(true);
            }
        });
    }
    {
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_refresh_lan_ips(move || {
            if let Some(u) = weak.upgrade() {
                populate_lan_ips(&u, &st);
                u.set_toast_message("Refreshed physical LAN adapters (VPNs excluded)".into());
                u.set_toast_visible(true);
            }
        });
    }
    {
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_copy_prescribed_network(move || {
            let snap = st.snapshot();
            let summary = format!(
                "IP Settings: Static | IP: {} | Gateway: {} | Prefix: 24 | DNS 1: {} | DNS 2: 0.0.0.0",
                snap.prescribed_stb_ip, snap.prescribed_gateway, snap.host_ip
            );
            copy_to_clipboard(&summary);
            show_toast(&weak, "Copied prescribed STB Static IP settings to clipboard");
        });
    }

    // -----------------------------------------------------------------------
    // Path C: Universal Non-Root Fixes (Wi-Fi Captive/Clock, 28m Sleep, BT Rescue)
    // -----------------------------------------------------------------------
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_fix_wifi_and_clock(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Fixing Wi-Fi captive portal, Private DNS & NTP clock...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::fix_wifi_captive_and_clock(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_fix_sleep_and_home(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Disabling 28-min sleep popup & repairing Home key...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::fix_sleep_popup_and_home_key(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_restore_critical_jio(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Restoring critical Jio BT remote, Settings & SDK packages...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::restore_critical_jio_packages(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                let m_c = msg.clone();
                let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(m_c.into()));
                show_toast(&weak_c, msg);
            });
        });
    }


    // -----------------------------------------------------------------------
    // Dedicated Live Telemetry, Rootless Play Store & `--user 0` Deep Debloat
    // -----------------------------------------------------------------------
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_refresh_telemetry(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let snap = telemetry::collect_telemetry(&assets::adb_bin_path(&dir), &target);
                let _ = weak_c.upgrade_in_event_loop(move |u| {
                    u.set_tele_header(snap.header_line.into());
                    u.set_tele_sub(snap.sub_line.into());
                    u.set_tele_temp_val(snap.temp_display.into());
                    u.set_tele_temp_status(snap.temp_status.into());
                    u.set_tele_temp_ratio(snap.temp_ratio);
                    u.set_tele_ram_val(snap.ram_display.into());
                    u.set_tele_ram_sub(snap.ram_sub.into());
                    u.set_tele_ram_ratio(snap.ram_ratio);
                    u.set_tele_storage_val(snap.storage_display.into());
                    u.set_tele_storage_sub(snap.storage_sub.into());
                    u.set_tele_storage_ratio(snap.storage_ratio);
                    u.set_tele_model(snap.model.into());
                    u.set_tele_soc(snap.board_soc.into());
                    u.set_tele_firmware(snap.firmware.into());
                    u.set_tele_kernel(snap.kernel.into());
                    u.set_tele_patch(snap.security_patch.into());
                    u.set_tele_boot_sec(snap.boot_security.into());
                    u.set_tele_display(snap.display_mode.into());
                    u.set_tele_network(snap.network_info.into());
                    u.set_tele_edid(snap.display_edid.into());
                    u.set_tele_top_rss(snap.top_rss.into());
                });
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_install_play_bundle(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing Aurora Store + microG Play Services...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::install_rootless_play_experience(
                    &assets::adb_bin_path(&dir),
                    &target,
                    move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_debloat_user0(move |cat| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let cat_str = cat.to_string();
            show_toast(&weak, "Running rootless --user 0 debloat...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::debloat_user0_category(&assets::adb_bin_path(&dir), &target, &cat_str))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_restore_user0_apps(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Restoring system apps via install-existing...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::restore_user0_system_apps(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_unblock_jio_keys(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::configure_rootless_play_permissions(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }

    // -----------------------------------------------------------------------
    // Power Features v1.3: Key Mapper, Auto-Updater, RethinkDNS & Aerial Views
    // -----------------------------------------------------------------------
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_sync_all_apps(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Checking sideloaded apps for updates...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::sync_all_sideloaded_apps(
                    &assets::adb_bin_path(&dir),
                    &target,
                    move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_setup_key_mapper(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing FOSS Key Mapper & configuring Jio remote...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::setup_key_mapper_on_stb(
                    &assets::adb_bin_path(&dir),
                    &target,
                    move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => {
                        let m_c = m.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(m_c.into()));
                        show_toast(&weak_c, m);
                    }
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_setup_rethinkdns(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing RethinkDNS Local VPN AdBlock...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::setup_rethinkdns_on_stb(
                    &assets::adb_bin_path(&dir),
                    &target,
                    move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_setup_aerial_views(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing 4K Aerial Views screensaver...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::setup_aerial_views_on_stb(
                    &assets::adb_bin_path(&dir),
                    &target,
                    move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => {
                        let m_c = m.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(m_c.into()));
                        show_toast(&weak_c, m);
                    }
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Performance, eMMC Maintenance, HDMI-CEC, Audio & RAM Suite (v1.4)
    // -----------------------------------------------------------------------
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_run_emmc_maintenance(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Purging caches & running eMMC fstrim (may take 10-20s)...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::run_emmc_cache_maintenance(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_optimize_apps_art(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Optimizing 3rd-party sideloaded apps with ART speed-profile...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let msg = adb::optimize_third_party_apps_art(
                    &assets::adb_bin_path(&dir),
                    &target,
                    move |m| show_toast(&w_prog, m),
                );
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_apply_wifi_log_boost(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::apply_zero_sleep_wifi_and_log_cut(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_set_dpad_speed(move |ms| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::set_dpad_long_press_ms(&assets::adb_bin_path(&dir), &target, ms as u32))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_enable_hdmi_cec(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::enable_hdmi_cec(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_set_audio_mode(move |mode| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let m_str = mode.to_string();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::set_audio_passthrough_mode(&assets::adb_bin_path(&dir), &target, &m_str))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_flush_ram_4k(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::flush_ram_for_4k(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_set_app_freezer(move |en| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::set_cached_apps_freezer(&assets::adb_bin_path(&dir), &target, en))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_set_cached_cap(move |cap| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::set_cached_process_cap(&assets::adb_bin_path(&dir), &target, cap))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_debloat_ram_group(move |grp| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let g_str = grp.to_string();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::debloat_ram_target(&assets::adb_bin_path(&dir), &target, &g_str))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }

    // -----------------------------------------------------------------------
    // Packaged Live TV Mirroring & Pop-Out Control (scrcpy v5.0.1)
    // -----------------------------------------------------------------------
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_launch_scrcpy(move |popout| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first before opening Live TV Screen.");
                return;
            };
            show_toast(&weak, if popout { "Preparing Pop-Out TV Screen..." } else { "Preparing Full Live TV Control..." });
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = scrcpy::launch_live_tv_screen(
                    &assets::adb_bin_path(&dir),
                    &target,
                    popout,
                    move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_fix_aurora_shevery(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Fixing Aurora Store background permissions & starting Shevery...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::setup_and_start_shevery_for_aurora(
                    &assets::adb_bin_path(&dir),
                    &target,
                    &move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    // -----------------------------------------------------------------------
    // Log Copy/Export, Screenshots Folder & Aurora ADB Split-APK Installer
    // -----------------------------------------------------------------------
    {
        let weak = ui.as_weak();
        ui.on_copy_provision_log(move || {
            if let Some(u) = weak.upgrade() {
                let txt = u.get_logs_text().to_string();
                match copy_text_to_os_clipboard(&txt) {
                    Ok(()) => show_toast(&weak, "Diagnostic Event Log copied to clipboard!"),
                    Err(e) => show_toast(&weak, e),
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_export_provision_log(move || {
            if let Some(u) = weak.upgrade() {
                let txt = u.get_logs_text().to_string();
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let out_file = ferrostb_logs_dir().join(format!("FerroSTB_log_{}.txt", ts));
                match std::fs::write(&out_file, txt) {
                    Ok(()) => {
                        open_dir_in_file_manager(&ferrostb_logs_dir());
                        show_toast(&weak, format!("Exported log to {}", out_file.display()));
                    }
                    Err(e) => show_toast(&weak, format!("Failed exporting log: {}", e)),
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_open_screenshots_dir(move || {
            let dir = ferrostb_pictures_dir();
            open_dir_in_file_manager(&dir);
            show_toast(&weak, format!("Screenshots folder: {}", dir.display()));
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_install_aurora_downloads(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing downloaded Aurora Store APKs directly via ADB...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Ok(dir) = assets::extract_adb_only() else {
                    show_toast(&weak_c, "ADB extraction failed");
                    return;
                };
                let w_prog = weak_c.clone();
                let res = adb::install_aurora_downloads_via_adb(
                    &assets::adb_bin_path(&dir),
                    &target,
                    &move |msg| show_toast(&w_prog, msg),
                );
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    // Start / Stop Provisioning
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_start_provision(move || {
            let fam = weak
                .upgrade()
                .map(|u| {
                    if u.get_selected_family().eq_ignore_ascii_case("jms") {
                        StbFamily::Jms
                    } else {
                        StbFamily::Jhs
                    }
                })
                .unwrap_or(StbFamily::Jhs);
            let st_run = st.clone();
            rt_c.spawn(async move {
                provisioner::run_provisioning_pipeline(fam, st_run).await;
            });
            show_toast(&weak, "Provisioning servers starting...");
        });
    }
    {
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_stop_provision(move || {
            st.stop_provision();
            provisioner::cleanup_firewall_and_services();
            show_toast(&weak, "Provisioning stopped & firewall rules cleaned up");
        });
    }

    // Connect / Auto-Detect STB
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_connect_stb(move |ip| {
            let ip_s = ip.trim().to_string();
            if ip_s.is_empty() {
                show_toast(&weak, "Enter a Jio STB IP address first");
                return;
            }
            show_toast(&weak, format!("Connecting to {}...", ip_s));
            let st_c = st.clone();
            let weak_c = weak.clone();
            let rt_inner = rt_c.clone();
            let cache_c = cache.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| adb::connect_target(&assets::adb_bin_path(&dir), &ip_s));
                match res {
                    Ok(target) => {
                        st_c.set_active_target(Some(target.clone()));
                        show_toast(&weak_c, format!("Connected to {}", target));
                        trigger_refresh_packages(&rt_inner, &st_c, &cache_c, &weak_c);
                    }
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_detect_stb(move || {
            let st_c = st.clone();
            let weak_c = weak.clone();
            let rt_inner = rt_c.clone();
            let cache_c = cache.clone();
            rt_c.spawn_blocking(move || {
                let found = assets::extract_adb_only()
                    .ok()
                    .and_then(|dir| adb::auto_detect_connected_stb(&assets::adb_bin_path(&dir)));
                if let Some(target) = found {
                    st_c.set_active_target(Some(target.clone()));
                    let ip_only = target.split(':').next().unwrap_or(&target).to_string();
                    let _ = weak_c.upgrade_in_event_loop(move |u| {
                        u.set_stb_ip_input(ip_only.into());
                    });
                    show_toast(&weak_c, format!("Auto-detected {}", target));
                    trigger_refresh_packages(&rt_inner, &st_c, &cache_c, &weak_c);
                } else {
                    show_toast(&weak_c, "No authorized STB found in 'adb devices'");
                }
            });
        });
    }

    // Obtainium & Aurora / Play Store Search / Download / Sideload
    {
        let rt_c = rt.clone();
        let s_cache = store_cache.clone();
        let i_cache = icon_cache.clone();
        let gen_ref = search_gen.clone();
        let weak = ui.as_weak();
        ui.on_store_search(move |query| {
            let q_s = query.trim().to_string();
            let next_gen = gen_ref.fetch_add(1, Ordering::SeqCst) + 1;
            let weak_c = weak.clone();
            let cache_c = s_cache.clone();
            let icon_c = i_cache.clone();
            let gen_c = gen_ref.clone();
            let rt_icons = rt_c.clone();

            let _ = weak.upgrade_in_event_loop(move |u| {
                u.set_store_loading(true);
                u.set_store_status(
                    if q_s.is_empty() {
                        "Loading curated Android TV essentials...".to_string()
                    } else {
                        format!("Searching Aurora / Play Catalog, Obtainium & F-Droid for '{}'...", q_s)
                    }
                    .into(),
                );
            });
            let q_run = query.trim().to_string();
            rt_c.spawn(async move {
                let res = store::search_catalog(&q_run).await;
                let _ = weak_c.upgrade_in_event_loop(move |u| {
                    u.set_store_loading(false);
                    match res {
                        Ok(list) => {
                            let count = list.len();
                            if let Ok(mut guard) = cache_c.lock() {
                                *guard = list.clone();
                            }
                            if let Ok(ic) = icon_c.lock() {
                                apply_store_filter(&u, &list, &ic);
                            }
                            u.set_store_status(
                                format!("Found {} package(s) across Aurora / Play, Obtainium & F-Droid.", count).into(),
                            );
                            spawn_icon_loaders(&rt_icons, &list, &cache_c, &icon_c, &gen_c, next_gen, &u.as_weak());
                        }
                        Err(err) => {
                            u.set_store_status(err.into());
                        }
                    }
                });
            });
        });
    }
    {
        let s_cache = store_cache.clone();
        let i_cache = icon_cache.clone();
        let weak = ui.as_weak();
        ui.on_store_filter_changed(move || {
            if let (Some(u), Ok(list), Ok(ic)) = (weak.upgrade(), s_cache.lock(), i_cache.lock()) {
                apply_store_filter(&u, &list, &ic);
            }
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let s_cache = store_cache.clone();
        let p_cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_store_install_app(move |idx| {
            let Some(_target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB in the banner above before sideloading.");
                return;
            };
            let entry = s_cache
                .lock()
                .ok()
                .and_then(|list| list.get(idx as usize).cloned());
            let Some(app_entry) = entry else {
                return;
            };
            let app_name = app_entry.name.clone();
            let weak_c = weak.clone();
            let rt_inner = rt_c.clone();
            let st_c = st.clone();
            let p_cache_c = p_cache.clone();

            let _ = weak.upgrade_in_event_loop(move |u| {
                u.set_store_busy(true);
                u.set_store_progress(0.04);
                u.set_store_status(format!("Starting download for {}...", app_name).into());
            });
            show_toast(&weak, format!("Downloading {}...", app_entry.name));

            let target_run = st.active_target().unwrap_or_default();
            let weak_prog = weak_c.clone();
            rt_c.spawn(async move {
                let res = store::download_and_sideload(app_entry, target_run, move |prog, msg| {
                    let _ = weak_prog.upgrade_in_event_loop(move |u| {
                        u.set_store_progress(prog);
                        u.set_store_status(msg.into());
                    });
                })
                .await;
                match res {
                    Ok(msg) => {
                        let m_c = msg.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| {
                            u.set_store_busy(false);
                            u.set_store_progress(1.0);
                            u.set_store_status(m_c.into());
                        });
                        show_toast(&weak_c, msg);
                        trigger_refresh_packages(&rt_inner, &st_c, &p_cache_c, &weak_c);
                    }
                    Err(e) => {
                        let e_c = e.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| {
                            u.set_store_busy(false);
                            u.set_store_progress(0.0);
                            u.set_store_status(e_c.into());
                        });
                        show_toast(&weak_c, e);
                    }
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let s_cache = store_cache.clone();
        let weak = ui.as_weak();
        ui.on_store_download_only(move |idx| {
            let entry = s_cache
                .lock()
                .ok()
                .and_then(|list| list.get(idx as usize).cloned());
            let Some(app_entry) = entry else {
                return;
            };
            let weak_c = weak.clone();
            let weak_prog = weak.clone();
            let _ = weak.upgrade_in_event_loop(|u| {
                u.set_store_busy(true);
                u.set_store_progress(0.04);
            });
            show_toast(&weak, format!("Downloading {} APK...", app_entry.name));
            rt_c.spawn(async move {
                let res = store::download_store_apk(&app_entry, "armeabi-v7a", move |prog, msg| {
                    let _ = weak_prog.upgrade_in_event_loop(move |u| {
                        u.set_store_progress(prog);
                        u.set_store_status(msg.into());
                    });
                })
                .await
                .and_then(|p| store::save_to_downloads_folder(&p));
                match res {
                    Ok(saved) => {
                        let msg = format!("Saved APK to {}", saved.display());
                        let m_c = msg.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| {
                            u.set_store_busy(false);
                            u.set_store_progress(1.0);
                            u.set_store_status(m_c.into());
                        });
                        show_toast(&weak_c, msg);
                    }
                    Err(e) => {
                        let e_c = e.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| {
                            u.set_store_busy(false);
                            u.set_store_progress(0.0);
                            u.set_store_status(e_c.into());
                        });
                        show_toast(&weak_c, e);
                    }
                }
            });
        });
    }

    // Browse & Install Local APK
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_browse_apk(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let rt_inner = rt_c.clone();
            let st_c = st.clone();
            let cache_c = cache.clone();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let Some(apk_path) = rfd::FileDialog::new()
                    .set_title("Select Android APK to Sideload")
                    .add_filter("Android Package (*.apk)", &["apk"])
                    .pick_file()
                else {
                    return;
                };
                let fname = apk_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "app.apk".to_string());
                let path_display = apk_path.to_string_lossy().to_string();
                let _ = weak_c.upgrade_in_event_loop(move |u| {
                    u.set_apk_path_input(path_display.into());
                    u.set_upload_status(format!("Installing {}...", fname).into());
                });
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| adb::install_apk_file(&assets::adb_bin_path(&dir), &target, &apk_path));
                match res {
                    Ok(m) => {
                        let m_c = m.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| u.set_upload_status(m_c.into()));
                        show_toast(&weak_c, m);
                        trigger_refresh_packages(&rt_inner, &st_c, &cache_c, &weak_c);
                    }
                    Err(e) => {
                        let e_c = e.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| u.set_upload_status(e_c.into()));
                        show_toast(&weak_c, e);
                    }
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_install_apk_path(move |raw_path| {
            let clean = raw_path.trim().trim_matches('"').trim_matches('\'').to_string();
            if clean.is_empty() {
                show_toast(&weak, "Enter a valid .apk file path");
                return;
            }
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing APK...");
            let rt_inner = rt_c.clone();
            let st_c = st.clone();
            let cache_c = cache.clone();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| {
                        adb::install_apk_file(&assets::adb_bin_path(&dir), &target, &PathBuf::from(&clean))
                    });
                match res {
                    Ok(m) => {
                        let m_c = m.clone();
                        let _ = weak_c.upgrade_in_event_loop(move |u| u.set_upload_status(m_c.into()));
                        show_toast(&weak_c, m);
                        trigger_refresh_packages(&rt_inner, &st_c, &cache_c, &weak_c);
                    }
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    // Installed Packages Refresh / Filter / Uninstall / Restore / Backup
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_refresh_packages(move || {
            if st.active_target().is_none() {
                show_toast(&weak, "No STB connected. Enter your STB IP in the Connect banner first.");
                return;
            }
            trigger_refresh_packages(&rt_c, &st, &cache, &weak);
        });
    }
    {
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_filter_packages_changed(move || {
            if let (Some(u), Ok(list)) = (weak.upgrade(), cache.lock()) {
                apply_package_filter(&u, &list);
            }
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_uninstall_package(move |pkg| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let pkg_s = pkg.to_string();
            show_toast(&weak, format!("Removing {}...", pkg_s));
            let rt_inner = rt_c.clone();
            let st_c = st.clone();
            let cache_c = cache.clone();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| adb::safe_uninstall(&assets::adb_bin_path(&dir), &target, &[pkg_s]))
                    .unwrap_or_default();
                show_toast(&weak_c, lines.first().cloned().unwrap_or_else(|| "Done".into()));
                trigger_refresh_packages(&rt_inner, &st_c, &cache_c, &weak_c);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let cache = pkgs_cache.clone();
        let weak = ui.as_weak();
        ui.on_restore_package(move |pkg| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let pkg_s = pkg.to_string();
            show_toast(&weak, format!("Restoring {}...", pkg_s));
            let rt_inner = rt_c.clone();
            let st_c = st.clone();
            let cache_c = cache.clone();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| adb::restore_packages(&assets::adb_bin_path(&dir), &target, &[pkg_s]))
                    .unwrap_or_default();
                show_toast(&weak_c, lines.first().cloned().unwrap_or_else(|| "Restored".into()));
                trigger_refresh_packages(&rt_inner, &st_c, &cache_c, &weak_c);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_backup_package(move |pkg| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let pkg_s = pkg.to_string();
            show_toast(&weak, format!("Backing up {}.apk...", pkg_s));
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| adb::backup_apk(&assets::adb_bin_path(&dir), &target, &pkg_s));
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    // Launchers & Shield Callbacks
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_scan_launchers(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let list = assets::extract_adb_only()
                    .ok()
                    .map(|dir| adb::discover_home_launchers(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_default();
                let count = list.len();
                let shared: Vec<SharedString> = list.into_iter().map(Into::into).collect();
                let _ = weak_c.upgrade_in_event_loop(move |u| {
                    u.set_launchers(ModelRc::new(VecModel::from(shared)));
                    u.set_shield_output(format!("Found {} third-party launcher(s).", count).into());
                });
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_activate_launcher(move |comp| {
            let comp_s = comp.trim().to_string();
            if comp_s.is_empty() {
                show_toast(&weak, "Enter a launcher component name");
                return;
            }
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, format!("Activating {}...", comp_s));
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| adb::activate_launcher(&assets::adb_bin_path(&dir), &target, &comp_s))
                    .unwrap_or_default();
                let out = lines.join("\n");
                let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(out.into()));
                show_toast(&weak_c, "Launcher activated & locked");
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_supercharge_tvos(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Installing & supercharging tvOS Launcher...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_runtime_assets()
                    .map(|dir| adb::supercharge_tvos(&assets::adb_bin_path(&dir), &target, &dir))
                    .unwrap_or_default();
                let out = lines.join("\n");
                let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(out.into()));
                show_toast(&weak_c, "tvOS Launcher installed & supercharged");
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_fix_home(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Neutralizing stock Jio launchers...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| adb::fix_home_button(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_default();
                let out = lines.join("\n");
                let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(out.into()));
                show_toast(&weak_c, "Stock Jio launchers neutralized & Home locked");
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_remove_ads(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Removing boot ads & promo screensavers...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| adb::remove_boot_ads(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_default();
                let out = lines.join("\n");
                let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(out.into()));
                show_toast(&weak_c, "Boot ads & promo screensavers removed");
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_block_redownloads(move |kw| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let kw_opt = {
                let trimmed = kw.trim().to_string();
                if trimmed.is_empty() { None } else { Some(trimmed) }
            };
            show_toast(&weak, "Applying auto-redownload shield...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| {
                        adb::block_auto_redownloads(
                            &assets::adb_bin_path(&dir),
                            &target,
                            kw_opt.as_deref(),
                        )
                    })
                    .unwrap_or_default();
                let out = lines.join("\n");
                let _ = weak_c.upgrade_in_event_loop(move |u| u.set_shield_output(out.into()));
                show_toast(&weak_c, "Auto-redownload shield applied");
            });
        });
    }

    // Tweaks, Private DNS, Remote, Screenshot, Reboot
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_boost_perf(move |scale| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let scale_s = scale.to_string();
            show_toast(&weak, format!("Setting animation scale to {}x...", scale_s));
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let lines = assets::extract_adb_only()
                    .map(|dir| adb::boost_performance(&assets::adb_bin_path(&dir), &target, &scale_s))
                    .unwrap_or_default();
                show_toast(&weak_c, lines.first().cloned().unwrap_or_else(|| "Boost complete".into()));
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_sync_clock(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Syncing STB clock & configuring Google NTP...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::sync_clock_and_fix_ntp(&assets::adb_bin_path(&dir), &target))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_set_private_dns(move |host| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let host_opt = {
                let t = host.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let msg = assets::extract_adb_only()
                    .map(|dir| adb::set_private_dns(&assets::adb_bin_path(&dir), &target, host_opt.as_deref()))
                    .unwrap_or_else(|e| e.to_string());
                show_toast(&weak_c, msg);
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_remote_action(move |action, text| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let act = action.to_string();
            let txt_opt = {
                let t = text.trim().to_string();
                if t.is_empty() { None } else { Some(t) }
            };
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| adb::remote_action(&assets::adb_bin_path(&dir), &target, &act, txt_opt.as_deref()));
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_capture_screenshot(move || {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            show_toast(&weak, "Capturing TV screen...");
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| adb::capture_screenshot_bytes(&assets::adb_bin_path(&dir), &target))
                    .and_then(|png| {
                        let ts = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let saved_path = ferrostb_pictures_dir().join(format!("FerroSTB_{}.png", ts));
                        let saved = std::fs::write(&saved_path, &png).is_ok();
                        let rgba = image::load_from_memory(&png)
                            .map_err(|e| e.to_string())?
                            .to_rgba8();
                        let (w, h) = rgba.dimensions();
                        Ok((rgba.into_raw(), w, h, saved))
                    });
                match res {
                    Ok((raw, w, h, saved)) => {
                        let _ = weak_c.upgrade_in_event_loop(move |u| {
                            let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&raw, w, h);
                            u.set_screenshot_image(Image::from_rgba8(buf));
                            u.set_has_screenshot(true);
                            u.set_toast_message(
                                if saved {
                                    "Screenshot captured & saved to Pictures/FerroSTB!"
                                } else {
                                    "Screenshot captured!"
                                }
                                .into(),
                            );
                            u.set_toast_visible(true);
                        });
                    }
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_reboot_stb(move |mode| {
            let Some(target) = st.active_target() else {
                show_toast(&weak, "Connect to your Jio STB first");
                return;
            };
            let mode_s = mode.to_string();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map_err(|e| e.to_string())
                    .and_then(|dir| adb::reboot_action(&assets::adb_bin_path(&dir), &target, &mode_s));
                match res {
                    Ok(m) => show_toast(&weak_c, m),
                    Err(e) => show_toast(&weak_c, e),
                }
            });
        });
    }

    // Advanced ADB Terminal
    {
        let rt_c = rt.clone();
        let st = state.clone();
        let weak = ui.as_weak();
        ui.on_run_term_cmd(move |cmd| {
            let cmd_s = cmd.trim().to_string();
            if cmd_s.is_empty() {
                return;
            }
            if let Some(u) = weak.upgrade() {
                let mut cur = u.get_term_output().to_string();
                cur.push_str(&format!("\n$ adb {}\n", cmd_s));
                u.set_term_output(cur.into());
                u.set_term_input("".into());
            }
            let target = st.active_target();
            let weak_c = weak.clone();
            rt_c.spawn_blocking(move || {
                let res = assets::extract_adb_only()
                    .map(|dir| adb::run_raw_adb_command(&assets::adb_bin_path(&dir), target.as_deref(), &cmd_s));
                let chunk = match res {
                    Ok(r) => {
                        let mut out = String::new();
                        if !r.stdout.is_empty() {
                            out.push_str(&r.stdout);
                        }
                        if !r.stderr.is_empty() {
                            out.push_str(&format!("[stderr] {}", r.stderr));
                        }
                        if out.is_empty() {
                            out.push_str(&format!("(exit {})\n", r.exit_code));
                        }
                        out
                    }
                    Err(e) => format!("[error] {}\n", e),
                };
                let _ = weak_c.upgrade_in_event_loop(move |u| {
                    let mut cur = u.get_term_output().to_string();
                    cur.push_str(&chunk);
                    u.set_term_output(cur.into());
                });
            });
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_clear_term(move || {
            if let Some(u) = weak.upgrade() {
                u.set_term_output("".into());
            }
        });
    }

    // Toast dismiss & Clean Exit
    {
        let weak = ui.as_weak();
        ui.on_dismiss_toast(move || {
            if let Some(u) = weak.upgrade() {
                u.set_toast_visible(false);
            }
        });
    }
    {
        let st = state.clone();
        ui.on_clean_exit(move || {
            st.stop_provision();
            provisioner::cleanup_firewall_and_services();
            let _ = slint::quit_event_loop();
        });
    }

    // Live State Sync Timer (700ms)
    let poll_timer = Timer::default();
    {
        let st = state.clone();
        let weak = ui.as_weak();
        poll_timer.start(TimerMode::Repeated, Duration::from_millis(700), move || {
            let Some(u) = weak.upgrade() else {
                return;
            };
            let snap = st.snapshot();

            u.set_host_ip(snap.host_ip.into());
            u.set_prescribed_stb_ip(snap.prescribed_stb_ip.into());
            u.set_prescribed_gateway(snap.prescribed_gateway.into());
            u.set_ipv6_leak_detected(snap.ipv6_leak_detected);
            u.set_auto_switched_note(snap.auto_switched_note.into());
            u.set_jhs_cert_ready(snap.jhs_cert_ready);
            u.set_jhs_cert_source(snap.jhs_cert_source.into());
            u.set_prov_status(snap.status.into());
            u.set_step_label(snap.step_label.into());
            u.set_current_step(snap.current_step as i32);
            u.set_dns_hits(snap.dns_spoof_count as i32);
            u.set_detected_stb_ip(
                snap.detected_stb_ip
                    .map(|ip| format!("STB: {}", ip))
                    .unwrap_or_else(|| "Waiting for STB...".to_string())
                    .into(),
            );

            let bound = [snap.dns_bound, snap.ntp_bound, snap.http_bound, snap.cwmp_bound]
                .into_iter()
                .filter(|&b| b)
                .count();
            u.set_ports_label(
                if bound > 0 {
                    format!("{}/4 Active", bound)
                } else {
                    "Idle".to_string()
                }
                .into(),
            );

            if let Some(ref target) = snap.active_target {
                u.set_stb_connected(true);
                u.set_active_target(target.clone().into());
            } else {
                u.set_stb_connected(false);
                u.set_active_target("".into());
            }

            if !snap.success_summary.is_empty() {
                let bullets = snap
                    .success_summary
                    .iter()
                    .map(|s| format!("• {}", s))
                    .collect::<Vec<_>>()
                    .join("\n");
                u.set_success_summary_text(bullets.into());
            }

            if let Some(ref fail) = snap.failure {
                u.set_failure_title(format!("Failed at [{}]: {}", fail.stage, fail.title).into());
                u.set_failure_reason(fail.reason.clone().into());
                let fixes = fail
                    .fixes
                    .iter()
                    .map(|f| format!("• {}", f))
                    .collect::<Vec<_>>()
                    .join("\n");
                u.set_failure_fixes_text(fixes.into());
            }

            if !snap.logs.is_empty() {
                let text = snap
                    .logs
                    .iter()
                    .map(|l| format!("{} [{}] {}", l.ts, l.stage, l.message))
                    .collect::<Vec<_>>()
                    .join("\n");
                u.set_logs_text(text.into());
            }
        });
    }

    ui.run()?;
    state.stop_provision();
    provisioner::cleanup_firewall_and_services();
    Ok(())
}

fn ferrostb_pictures_dir() -> std::path::PathBuf {
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let dir = std::path::PathBuf::from(profile).join("Pictures").join("FerroSTB");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        let dir = std::path::PathBuf::from(home).join("Pictures").join("FerroSTB");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let dir = std::env::temp_dir().join("FerroSTB_Screenshots");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn ferrostb_logs_dir() -> std::path::PathBuf {
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let dir = std::path::PathBuf::from(profile).join("Documents").join("FerroSTB_Logs");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        let dir = std::path::PathBuf::from(home).join("Documents").join("FerroSTB_Logs");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    let dir = std::env::temp_dir().join("FerroSTB_Logs");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn copy_text_to_os_clipboard(content: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("clip");
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("pbcopy");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = Command::new("sh");
    #[cfg(all(unix, not(target_os = "macos")))]
    cmd.args(["-c", "if command -v wl-copy >/dev/null; then wl-copy; elif command -v xclip >/dev/null; then xclip -selection clipboard; else xsel --clipboard --input; fi"]);

    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Clipboard tool failed: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
    }
    let _ = child.wait();
    Ok(())
}

fn open_dir_in_file_manager(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(dir).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(dir).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}
