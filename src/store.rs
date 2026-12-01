use crate::adb;
use crate::assets;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct StoreEntry {
    pub name: String,
    pub pkg_id: String,
    pub version: String,
    pub source: String, // "Obtainium" | "Aurora / F-Droid" | "TV Essentials"
    pub summary: String,
    /// Either a direct "https://...apk" URL or "gh:owner/repo" resolved at download time
    pub download_url: String,
    pub repo_url: String,
}

#[derive(Deserialize)]
struct GhSearchResp {
    #[serde(default)]
    items: Vec<GhRepo>,
}

#[derive(Deserialize)]
struct GhRepo {
    full_name: String,
    name: String,
    description: Option<String>,
    html_url: String,
    stargazers_count: Option<u64>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct FdroidSearchResp {
    #[serde(default)]
    apps: Vec<FdroidSearchApp>,
}

#[derive(Deserialize)]
struct FdroidSearchApp {
    name: String,
    summary: Option<String>,
    url: String,
}

#[derive(Deserialize)]
struct FdroidPkgResp {
    #[serde(rename = "suggestedVersionCode")]
    suggested_version_code: Option<i64>,
    #[serde(default)]
    packages: Vec<FdroidPkgVersion>,
}

#[derive(Deserialize)]
struct FdroidPkgVersion {
    #[serde(rename = "versionName")]
    version_name: Option<String>,
    #[serde(rename = "versionCode")]
    version_code: Option<i64>,
}

fn build_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("FerroSTB/1.0.0 (AndroidTV; Obtainium-Aurora-Bridge)")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| format!("HTTP client init failed: {}", e))
}

pub fn curated_tv_essentials() -> Vec<StoreEntry> {
    vec![
        StoreEntry {
            name: "Obtainium (FOSS App Updater)".to_string(),
            pkg_id: "dev.imranr.obtainium".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Install & auto-update Android apps directly from GitHub, GitLab & F-Droid releases on your STB.".to_string(),
            download_url: "gh:ImranR98/Obtainium".to_string(),
            repo_url: "https://github.com/ImranR98/Obtainium".to_string(),
        },
        StoreEntry {
            name: "Aurora Store (Google Play Client)".to_string(),
            pkg_id: "com.aurora.store".to_string(),
            version: "v4.8.5".to_string(),
            source: "Aurora / F-Droid".to_string(),
            summary: "Open-source Play Store client with anonymous login—browse & install Play Store TV apps without Google Play Services.".to_string(),
            download_url: "aurora:official".to_string(),
            repo_url: "https://gitlab.com/AuroraOSS/AuroraStore".to_string(),
        },
        StoreEntry {
            name: "SmartTube (Ad-Free YouTube TV)".to_string(),
            pkg_id: "com.teamsmart.videomanager.tv".to_string(),
            version: "Latest Stable".to_string(),
            source: "Obtainium".to_string(),
            summary: "Ad-free 4K YouTube client with SponsorBlock, AFR, and full Jio remote D-pad support.".to_string(),
            download_url: "gh:yuliskov/SmartTube".to_string(),
            repo_url: "https://github.com/yuliskov/SmartTube".to_string(),
        },
        StoreEntry {
            name: "Projectivy Launcher (Clean TV Home)".to_string(),
            pkg_id: "com.spocky.projengmenu".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Fast, customizable ad-free Android TV launcher with profiles and HDMI input shortcuts.".to_string(),
            download_url: "gh:spocky/miproja1".to_string(),
            repo_url: "https://github.com/spocky/miproja1".to_string(),
        },
        StoreEntry {
            name: "Nova Video Player".to_string(),
            pkg_id: "org.courville.nova".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Hardware-accelerated open-source media player with SMB/DLNA network share & subtitle support.".to_string(),
            download_url: "gh:nova-video-player/aos-AVP".to_string(),
            repo_url: "https://github.com/nova-video-player/aos-AVP".to_string(),
        },
        StoreEntry {
            name: "LocalSend (LAN File & APK Transfer)".to_string(),
            pkg_id: "org.localsend.localsend_app".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Send APKs, movies, and photos from your phone or PC to the Jio STB over local Wi-Fi.".to_string(),
            download_url: "gh:localsend/localsend".to_string(),
            repo_url: "https://github.com/localsend/localsend".to_string(),
        },
        StoreEntry {
            name: "NewPipe (Lightweight YouTube)".to_string(),
            pkg_id: "org.schabi.newpipe".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Lightweight privacy-friendly YouTube & PeerTube player without Google dependencies.".to_string(),
            download_url: "gh:TeamNewPipe/NewPipe".to_string(),
            repo_url: "https://github.com/TeamNewPipe/NewPipe".to_string(),
        },
        StoreEntry {
            name: "Kodi Media Center".to_string(),
            pkg_id: "org.xbmc.kodi".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Full-featured 10-foot home theater hub for local media, IPTV, and streaming add-ons.".to_string(),
            download_url: "gh:xbmc/xbmc".to_string(),
            repo_url: "https://github.com/xbmc/xbmc".to_string(),
        },
        StoreEntry {
            name: "F-Droid Official Client".to_string(),
            pkg_id: "org.fdroid.fdroid".to_string(),
            version: "Official Release".to_string(),
            source: "Aurora / F-Droid".to_string(),
            summary: "Free and Open Source Android app repository client.".to_string(),
            download_url: "https://f-droid.org/F-Droid.apk".to_string(),
            repo_url: "https://f-droid.org".to_string(),
        },
    ]
}

fn extract_github_slug(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://github.com/").or_else(|| trimmed.strip_prefix("http://github.com/")) {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 2 && !parts[0].is_empty() && !parts[1].is_empty() {
            return Some(format!("{}/{}", parts[0], parts[1]));
        }
    }
    if !trimmed.contains(' ') && !trimmed.contains(':') && trimmed.matches('/').count() == 1 {
        let (owner, repo) = trimmed.split_once('/')?;
        if !owner.is_empty() && !repo.is_empty() {
            return Some(format!("{}/{}", owner, repo));
        }
    }
    None
}

pub async fn search_catalog(query: &str) -> Result<Vec<StoreEntry>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(curated_tv_essentials());
    }

    let client = build_http_client()?;
    let mut results: Vec<StoreEntry> = Vec::new();
    let q_low = q.to_ascii_lowercase();

    // Pin Aurora Store / Obtainium if searched directly
    for item in curated_tv_essentials() {
        if item.name.to_ascii_lowercase().contains(&q_low)
            || item.pkg_id.to_ascii_lowercase().contains(&q_low)
            || item.summary.to_ascii_lowercase().contains(&q_low)
        {
            results.push(item);
        }
    }

    // Direct Obtainium-style GitHub repo URL or owner/repo input
    if let Some(slug) = extract_github_slug(q) {
        let repo_name = slug.split('/').nth(1).unwrap_or(&slug).to_string();
        results.insert(
            0,
            StoreEntry {
                name: format!("{} (Direct GitHub Repo)", repo_name),
                pkg_id: slug.clone(),
                version: "Latest Release".to_string(),
                source: "Obtainium".to_string(),
                summary: format!("Fetch latest APK asset directly from https://github.com/{}", slug),
                download_url: format!("gh:{}", slug),
                repo_url: format!("https://github.com/{}", slug),
            },
        );
        return Ok(results);
    }

    // Run Obtainium (GitHub Releases) and Aurora/F-Droid searches concurrently
    let gh_fut = search_obtainium_github(&client, q);
    let fd_fut = search_aurora_fdroid(&client, q);
    let (gh_res, fd_res) = tokio::join!(gh_fut, fd_fut);

    if let Ok(gh_items) = gh_res {
        for item in gh_items {
            if !results.iter().any(|r| r.download_url == item.download_url) {
                results.push(item);
            }
        }
    }

    if let Ok(fd_items) = fd_res {
        for item in fd_items {
            if !results.iter().any(|r| r.pkg_id == item.pkg_id) {
                results.push(item);
            }
        }
    }

    if results.is_empty() {
        Err(format!("No APK packages found for '{}'. Try another keyword or paste a GitHub repo URL.", q))
    } else {
        Ok(results)
    }
}

async fn search_obtainium_github(client: &reqwest::Client, query: &str) -> Result<Vec<StoreEntry>, String> {
    let resp = client
        .get("https://api.github.com/search/repositories")
        .query(&[
            ("q", format!("{} android apk", query)),
            ("sort", "stars".to_string()),
            ("per_page", "8".to_string()),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("GitHub search HTTP {}", resp.status()));
    }

    let body: GhSearchResp = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for repo in body.items {
        let stars = repo.stargazers_count.unwrap_or(0);
        let desc = repo
            .description
            .unwrap_or_else(|| "GitHub Android release tracked via Obtainium source".to_string());
        out.push(StoreEntry {
            name: format!("{} ({}★)", repo.name, stars),
            pkg_id: repo.full_name.clone(),
            version: "GitHub Release".to_string(),
            source: "Obtainium".to_string(),
            summary: desc,
            download_url: format!("gh:{}", repo.full_name),
            repo_url: repo.html_url,
        });
    }
    Ok(out)
}

async fn search_aurora_fdroid(client: &reqwest::Client, query: &str) -> Result<Vec<StoreEntry>, String> {
    let resp = client
        .get("https://search.f-droid.org/api/search_apps")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("F-Droid search HTTP {}", resp.status()));
    }

    let data: FdroidSearchResp = resp.json().await.map_err(|e| e.to_string())?;
    let mut out = Vec::new();

    for app in data.apps.into_iter().take(10) {
        let pkg_id = app
            .url
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if pkg_id.is_empty() || !pkg_id.contains('.') {
            continue;
        }
        out.push(StoreEntry {
            name: app.name,
            pkg_id: pkg_id.clone(),
            version: "F-Droid / Aurora".to_string(),
            source: "Aurora / F-Droid".to_string(),
            summary: app.summary.unwrap_or_else(|| "Open-source Android APK package".to_string()),
            download_url: format!("fdroid:{}", pkg_id),
            repo_url: app.url,
        });
    }

    Ok(out)
}

fn score_apk_asset(filename: &str, stb_abi: &str) -> i32 {
    let low = filename.to_ascii_lowercase();
    if !low.ends_with(".apk") {
        return -10_000;
    }
    let mut score = 100;
    // Penalize x86/x86_64 builds since Jio STBs run ARM (armeabi-v7a / arm64-v8a)
    if low.contains("x86") {
        score -= 500;
    }
    if low.contains("universal") || (!low.contains("arm64") && !low.contains("armeabi") && !low.contains("v7a") && !low.contains("v8a")) {
        score += 40;
    }
    if stb_abi.contains("arm64") && (low.contains("arm64") || low.contains("v8a")) {
        score += 80;
    }
    if (low.contains("armeabi") || low.contains("v7a")) && !stb_abi.contains("arm64") {
        score += 80;
    }
    if low.contains("tv") || low.contains("leanback") {
        score += 35;
    }
    if low.contains("debug") || low.contains("unsigned") {
        score -= 60;
    }
    score
}

async fn resolve_github_apk_url(client: &reqwest::Client, slug: &str, stb_abi: &str) -> Result<(String, String), String> {
    let url = format!("https://api.github.com/repos/{}/releases/latest", slug);
    let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("No published GitHub release found for '{}' (HTTP {})", slug, resp.status()));
    }
    let rel: GhRelease = resp.json().await.map_err(|e| e.to_string())?;
    let tag = rel.tag_name.unwrap_or_else(|| "latest".to_string());

    let best = rel
        .assets
        .into_iter()
        .filter(|a| a.name.to_ascii_lowercase().ends_with(".apk"))
        .max_by_key(|a| score_apk_asset(&a.name, stb_abi))
        .ok_or_else(|| format!("Release {} for '{}' has no .apk asset attached", tag, slug))?;

    Ok((best.browser_download_url, best.name))
}

async fn resolve_fdroid_apk_url(client: &reqwest::Client, pkg_id: &str) -> Result<(String, String), String> {
    let meta_url = format!("https://f-droid.org/api/v1/packages/{}", pkg_id);
    let resp = client.get(&meta_url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("F-Droid metadata lookup failed for '{}' (HTTP {})", pkg_id, resp.status()));
    }
    let meta: FdroidPkgResp = resp.json().await.map_err(|e| e.to_string())?;
    let ver_code = meta
        .suggested_version_code
        .or_else(|| meta.packages.first().and_then(|p| p.version_code))
        .ok_or_else(|| format!("No version code found for '{}'", pkg_id))?;
    let ver_name = meta
        .packages
        .iter()
        .find(|p| p.version_code == Some(ver_code))
        .and_then(|p| p.version_name.clone())
        .unwrap_or_else(|| ver_code.to_string());

    let apk_url = format!("https://f-droid.org/repo/{}_{}.apk", pkg_id, ver_code);
    let filename = format!("{}-{}.apk", pkg_id, ver_name);
    Ok((apk_url, filename))
}

pub async fn download_store_apk(entry: &StoreEntry, stb_abi: &str) -> Result<PathBuf, String> {
    let client = build_http_client()?;
    let runtime = assets::extract_adb_only().map_err(|e| e.to_string())?;
    let dl_dir = runtime.join("store_downloads");
    fs::create_dir_all(&dl_dir).map_err(|e| e.to_string())?;

    let (direct_url, filename) = if let Some(slug) = entry.download_url.strip_prefix("gh:") {
        resolve_github_apk_url(&client, slug, stb_abi).await?
    } else if let Some(pkg_id) = entry.download_url.strip_prefix("fdroid:") {
        resolve_fdroid_apk_url(&client, pkg_id).await?
    } else if entry.download_url == "aurora:official" {
        // Try AuroraOSS official APK first, fall back to F-Droid repo if mirror is busy
        match client
            .get("https://www.auroraoss.com/files/AuroraStore/Release/AuroraStore-4.8.5.apk")
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => (
                "https://www.auroraoss.com/files/AuroraStore/Release/AuroraStore-4.8.5.apk".to_string(),
                "AuroraStore-4.8.5.apk".to_string(),
            ),
            _ => resolve_fdroid_apk_url(&client, "com.aurora.store").await?,
        }
    } else {
        let fname = entry
            .download_url
            .split('/')
            .last()
            .filter(|s| s.ends_with(".apk"))
            .unwrap_or("app.apk")
            .to_string();
        (entry.download_url.clone(), fname)
    };

    let safe_name: String = filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let dest = dl_dir.join(safe_name);

    let resp = client
        .get(&direct_url)
        .send()
        .await
        .map_err(|e| format!("Download failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("APK server returned HTTP {} for {}", resp.status(), direct_url));
    }

    let bytes = resp.bytes().await.map_err(|e| format!("Failed reading APK stream: {}", e))?;
    if bytes.len() < 4096 {
        return Err("Downloaded file was too small to be a valid APK".to_string());
    }

    fs::write(&dest, &bytes).map_err(|e| format!("Failed writing APK to disk: {}", e))?;
    Ok(dest)
}

pub async fn download_and_sideload(entry: StoreEntry, target: String) -> Result<String, String> {
    let target_c = target.clone();
    let stb_abi = tokio::task::spawn_blocking(move || {
        assets::extract_adb_only()
            .ok()
            .map(|dir| adb::adb_shell(&assets::adb_bin_path(&dir), &target_c, &["getprop", "ro.product.cpu.abilist"]))
            .unwrap_or_else(|| "armeabi-v7a".to_string())
    })
    .await
    .unwrap_or_else(|_| "armeabi-v7a".to_string());

    let apk_path = download_store_apk(&entry, &stb_abi).await?;
    let app_name = entry.name.clone();

    tokio::task::spawn_blocking(move || {
        let dir = assets::extract_adb_only().map_err(|e| e.to_string())?;
        let adb_bin = assets::adb_bin_path(&dir);
        adb::install_apk_file(&adb_bin, &target, &apk_path)
            .map(|_| format!("Downloaded & installed {} onto {}", app_name, target))
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()))
}

pub fn save_to_downloads_folder(src_apk: &Path) -> Result<PathBuf, String> {
    let base = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let downloads = base.join("Downloads");
    let _ = fs::create_dir_all(&downloads);
    let fname = src_apk.file_name().unwrap_or_default();
    let dest = downloads.join(fname);
    fs::copy(src_apk, &dest).map_err(|e| format!("Failed copying to Downloads: {}", e))?;
    Ok(dest)
}
