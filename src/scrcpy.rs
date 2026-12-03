use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const SCRCPY_VERSION: &str = "v5.0.1";

static ACTIVE_SCRCPY: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static CACHED_BIN: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static HW_HEVC_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

fn scrcpy_exe_name() -> &'static str {
    if cfg!(windows) {
        "scrcpy.exe"
    } else {
        "scrcpy"
    }
}

fn cache_root_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            return PathBuf::from(local).join("FerroSTB").join(format!("scrcpy-{}", SCRCPY_VERSION));
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("ferrostb")
                .join(format!("scrcpy-{}", SCRCPY_VERSION));
        }
    }
    std::env::temp_dir().join(format!("ferrostb-scrcpy-{}", SCRCPY_VERSION))
}

fn find_scrcpy_binary_recursive(root: &Path) -> Option<PathBuf> {
    let target_name = scrcpy_exe_name();
    let direct = root.join(target_name);
    if direct.is_file() {
        return Some(direct);
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let nested = p.join(target_name);
                if nested.is_file() {
                    return Some(nested);
                }
            }
        }
    }
    None
}

fn official_archive_asset() -> (&'static str, &'static str) {
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        return (
            "scrcpy-winarm64-v5.0.1.zip",
            "https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-winarm64-v5.0.1.zip",
        );
    }
    #[cfg(all(target_os = "windows", not(target_arch = "aarch64")))]
    {
        return (
            "scrcpy-win64-v5.0.1.zip",
            "https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-win64-v5.0.1.zip",
        );
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return (
            "scrcpy-macos-aarch64-v5.0.1.tar.gz",
            "https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-macos-aarch64-v5.0.1.tar.gz",
        );
    }
    #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
    {
        return (
            "scrcpy-macos-x86_64-v5.0.1.tar.gz",
            "https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-macos-x86_64-v5.0.1.tar.gz",
        );
    }
    #[cfg(target_os = "linux")]
    {
        return (
            "scrcpy-linux-x86_64-v5.0.1.tar.gz",
            "https://github.com/Genymobile/scrcpy/releases/download/v5.0.1/scrcpy-linux-x86_64-v5.0.1.tar.gz",
        );
    }
}

/// Locates bundled `scrcpy` next to the FerroSTB executable or in the local cache,
/// caching the resolved path in memory for instant subsequent launches.
pub fn ensure_scrcpy_binary<F: Fn(&str)>(on_progress: &F) -> Result<PathBuf, String> {
    let bin_lock = CACHED_BIN.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = bin_lock.lock() {
        if let Some(ref p) = *guard {
            if p.is_file() {
                return Ok(p.clone());
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(found) = find_scrcpy_binary_recursive(&dir.join("scrcpy"))
                .or_else(|| find_scrcpy_binary_recursive(dir))
            {
                if let Ok(mut guard) = bin_lock.lock() {
                    *guard = Some(found.clone());
                }
                return Ok(found);
            }
        }
    }

    let cache_dir = cache_root_dir();
    if let Some(found) = find_scrcpy_binary_recursive(&cache_dir) {
        if let Ok(mut guard) = bin_lock.lock() {
            *guard = Some(found.clone());
        }
        return Ok(found);
    }

    let (archive_name, url) = official_archive_asset();
    on_progress(&format!("Downloading official scrcpy {} (one-time setup)...", SCRCPY_VERSION));
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("Failed creating scrcpy cache dir: {}", e))?;

    let client = reqwest::blocking::Client::builder()
        .user_agent("FerroSTB/1.5.2")
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("Failed downloading scrcpy: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {} for {}", resp.status(), url));
    }
    let bytes = resp.bytes().map_err(|e| format!("Download read failed: {}", e))?;
    let archive_path = cache_dir.join(archive_name);
    std::fs::write(&archive_path, &bytes).map_err(|e| format!("Failed saving scrcpy archive: {}", e))?;

    on_progress("Extracting scrcpy live mirror runtime...");
    let mut extract = Command::new("tar");
    extract
        .args([
            "-xf",
            archive_path.to_str().unwrap_or(""),
            "-C",
            cache_dir.to_str().unwrap_or(""),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        extract.creation_flags(0x0800_0000);
    }
    let out = extract.output();

    #[cfg(windows)]
    if out.as_ref().map(|o| !o.status.success()).unwrap_or(true) {
        let mut ps = Command::new("powershell");
        ps.args([
            "-NoProfile",
            "-Command",
            &format!(
                "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                archive_path.display(),
                cache_dir.display()
            ),
        ]);
        use std::os::windows::process::CommandExt;
        ps.creation_flags(0x0800_0000);
        let _ = ps.output();
    }

    let _ = std::fs::remove_file(&archive_path);
    let found = find_scrcpy_binary_recursive(&cache_dir)
        .ok_or_else(|| "scrcpy extracted, but executable was not found in archive.".to_string())?;
    if let Ok(mut guard) = bin_lock.lock() {
        *guard = Some(found.clone());
    }
    Ok(found)
}

/// Checks once per STB whether a true hardware H.265/HEVC encoder is exposed by MediaCodec
/// (strictly ignoring software `c2.android.` and `OMX.google.` encoders so STB CPU stays low).
fn stb_has_hardware_hevc_encoder(adb_bin: &Path, target: &str) -> bool {
    let cache = HW_HEVC_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&val) = guard.get(target) {
            return val;
        }
    }

    let mut cmd = Command::new(adb_bin);
    cmd.args(["-s", target, "shell", "cat", "/vendor/etc/media_codecs.xml", "/vendor/etc/media_codecs_performance.xml"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let mut has_hw_hevc = false;
    if let Ok(out) = cmd.output() {
        let xml = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
        // Match vendor hardware HEVC encoder entries (e.g., OMX.amlogic.hevc.encoder / c2.amlogic.hevc.encoder)
        for line in xml.lines() {
            if line.contains("encoder")
                && (line.contains("hevc") || line.contains("h265"))
                && !line.contains("c2.android.")
                && !line.contains("omx.google.")
            {
                has_hw_hevc = true;
                break;
            }
        }
    }

    if let Ok(mut guard) = cache.lock() {
        guard.insert(target.to_string(), has_hw_hevc);
    }
    has_hw_hevc
}

/// Stops any previously launched FerroSTB scrcpy session so two encoders never contend on Amlogic VPU.
fn stop_previous_session() {
    let lock = ACTIVE_SCRCPY.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        if let Some(ref mut child) = *guard {
            let _ = child.kill();
            let _ = child.wait();
        }
        *guard = None;
    }
}

fn spawn_scrcpy_attempt(
    scrcpy_bin: &Path,
    adb_bin: &Path,
    target: &str,
    popout: bool,
    use_hevc: bool,
    use_cbr: bool,
) -> Result<Child, String> {
    let work_dir = scrcpy_bin.parent().unwrap_or_else(|| Path::new("."));
    let mut cmd = Command::new(scrcpy_bin);
    cmd.current_dir(work_dir)
        .env("ADB", adb_bin)
        .args([
            "-s",
            target,
            "--no-audio",
            "--hwdec=auto",
            "--no-mouse-hover",
            "--no-cleanup",
            "--keep-active",
            "--max-size=1920",
            "--max-fps=60",
        ]);

    if use_hevc {
        cmd.arg("--video-codec=h265");
    } else {
        cmd.arg("--video-codec=h264");
    }

    // Keyframe every 1s + instant 100ms repeat frame avoids both blurry scrolling and static-screen launch stalls.
    if use_cbr {
        cmd.arg("--video-codec-options=i-frame-interval:int=1,bitrate-mode:int=2,repeat-previous-frame-after:long=100000");
    } else {
        cmd.arg("--video-codec-options=i-frame-interval:int=1,repeat-previous-frame-after:long=100000");
    }

    if popout {
        cmd.args([
            "--always-on-top",
            "--window-title",
            "FerroSTB Live TV (Pop-Out)",
            "--window-width",
            "680",
            "--video-bit-rate=16M",
        ]);
    } else {
        cmd.args([
            "--window-title",
            "FerroSTB Live TV Control",
            "--video-bit-rate=20M",
        ]);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed launching scrcpy: {}", e))
}

/// Launches a crisp 1080p60 hardware-accelerated scrcpy window with automatic fallback if
/// a specific STB MediaCodec rejects HEVC or CBR rate control.
pub fn launch_live_tv_screen<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    popout: bool,
    on_progress: F,
) -> Result<String, String> {
    let scrcpy_bin = ensure_scrcpy_binary(&on_progress)?;
    stop_previous_session();

    let hw_hevc = stb_has_hardware_hevc_encoder(adb_bin, target);
    let codec_label = if hw_hevc { "H.265 HW" } else { "H.264 HW" };
    on_progress(&format!(
        "Launching {} ({} • 1080p60 Crisp Scroll)...",
        if popout { "Pop-Out TV" } else { "Full TV Control" },
        codec_label
    ));

    let mut child = spawn_scrcpy_attempt(&scrcpy_bin, adb_bin, target, popout, hw_hevc, true)?;

    // Quick 900ms health check: if the STB's MediaCodec rejected CBR or HEVC, auto-fallback to universal H.264 VBR
    std::thread::sleep(Duration::from_millis(900));
    let mut final_mode = format!("{} CBR", codec_label);
    if let Ok(Some(status)) = child.try_wait() {
        if !status.success() {
            on_progress("Switching to universal H.264 1080p60 profile...");
            child = spawn_scrcpy_attempt(&scrcpy_bin, adb_bin, target, popout, false, false)?;
            final_mode = "H.264 HW".to_string();
        }
    }

    let lock = ACTIVE_SCRCPY.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(child);
    }

    Ok(if popout {
        format!("Pop-Out TV active ({} • 1080p60 @ 16M). Alt+F=Fullscreen, Right-Click=Back, Middle-Click=Home.", final_mode)
    } else {
        format!("Full TV Control active ({} • 1080p60 @ 20M). Alt+F=Fullscreen, Right-Click=Back, Middle-Click=Home.", final_mode)
    })
}
