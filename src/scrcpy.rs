use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const SCRCPY_VERSION: &str = "v5.0.1";

static ACTIVE_SCRCPY: OnceLock<Mutex<Option<Child>>> = OnceLock::new();
static CACHED_BIN: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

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
        .user_agent("FerroSTB/1.2.1")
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

/// Launches rock-solid universal H.264 1080p60 scrcpy (compatible with all Amlogic STBs
/// and Intel/AMD/NVIDIA laptops without H.265/CBR black-screen stalls).
pub fn launch_live_tv_screen<F: Fn(&str)>(
    adb_bin: &Path,
    target: &str,
    popout: bool,
    on_progress: F,
) -> Result<String, String> {
    let scrcpy_bin = ensure_scrcpy_binary(&on_progress)?;
    stop_previous_session();

    on_progress(if popout {
        "Launching Smooth Pop-Out TV (720p60 @ 4M Wi-Fi)..."
    } else {
        "Launching Smooth Full TV Control (1080p60 @ 6M Wi-Fi)..."
    });

    let work_dir = scrcpy_bin.parent().unwrap_or_else(|| Path::new("."));
    let mut cmd = Command::new(&scrcpy_bin);
    cmd.current_dir(work_dir)
        .env("ADB", adb_bin)
        .args([
            "-s",
            target,
            "--no-audio",
            "--no-mouse-hover",
            "--no-cleanup",
            "--video-codec=h264",
            "--video-buffer=0",
            "--max-fps=60",
        ]);

    if popout {
        cmd.args([
            "--always-on-top",
            "--window-title",
            "FerroSTB Live TV (Pop-Out)",
            "--window-width",
            "680",
            "--max-size=1280",
            "--video-bit-rate=4M",
        ]);
    } else {
        cmd.args([
            "--window-title",
            "FerroSTB Live TV Control",
            "--max-size=1920",
            "--video-bit-rate=6M",
        ]);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed launching scrcpy: {}", e))?;

    let lock = ACTIVE_SCRCPY.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        *guard = Some(child);
    }

    Ok(if popout {
        "Pop-Out TV active (Smooth 720p60 @ 4M, zero buffer). Alt+F=Fullscreen, Right-Click=Back, Middle-Click=Home.".to_string()
    } else {
        "Full TV Control active (Smooth 1080p60 @ 6M, zero buffer). Alt+F=Fullscreen, Right-Click=Back, Middle-Click=Home.".to_string()
    })
}
