use crate::adb;
use crate::assets;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct StoreEntry {
    pub name: String,
    pub pkg_id: String,
    pub version: String,
    pub source: String, // "Aurora / Play" | "Obtainium" | "F-Droid"
    pub summary: String,
    pub icon_url: String,
    pub initials: String,
    /// Primary download target ("https://...apk", "gh:owner/repo", "fdroid:pkg", or "aurora:official")
    pub download_url: String,
    /// Ordered backup mirrors tried automatically if primary URL is blocked/unreachable
    pub fallback_urls: Vec<String>,
}

// --- Aptoide v7 Public Play Catalog API (commercial & TV APKs + icons) ---
#[derive(Deserialize)]
struct AptoideSearchResp {
    datalist: Option<AptoideDataList>,
}

#[derive(Deserialize)]
struct AptoideDataList {
    #[serde(default)]
    list: Vec<AptoideApp>,
}

#[derive(Deserialize)]
struct AptoideApp {
    name: String,
    package: String,
    icon: Option<String>,
    file: Option<AptoideFile>,
    stats: Option<AptoideStats>,
}

#[derive(Deserialize)]
struct AptoideFile {
    vername: Option<String>,
    path: Option<String>,
    path_alt: Option<String>,
    filesize: Option<u64>,
}

#[derive(Deserialize)]
struct AptoideStats {
    downloads: Option<u64>,
    rating: Option<AptoideRating>,
}

#[derive(Deserialize)]
struct AptoideRating {
    avg: Option<f64>,
}

// --- GitHub Releases API (Obtainium source) ---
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
    stargazers_count: Option<u64>,
    owner: Option<GhOwner>,
}

#[derive(Deserialize)]
struct GhOwner {
    avatar_url: Option<String>,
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

// --- F-Droid API ---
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
        .user_agent("Mozilla/5.0 (Linux; Android 11; JioSTB) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|e| format!("HTTP client init failed: {}", e))
}

pub fn make_initials(name: &str) -> String {
    let letters: String = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_ascii_uppercase();
    if letters.is_empty() {
        "AP".to_string()
    } else {
        letters
    }
}

pub fn curated_tv_essentials() -> Vec<StoreEntry> {
    vec![
        StoreEntry {
            name: "Nuvio TV (Official Android TV)".to_string(),
            pkg_id: "com.nuvio.tv".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Official open-source Nuvio Android TV streaming hub with Stremio add-ons, Trakt sync & ExoPlayer/MPV.".to_string(),
            icon_url: "https://github.com/NuvioMedia.png?size=96".to_string(),
            initials: "NU".to_string(),
            download_url: "gh:NuvioMedia/NuvioTV".to_string(),
            fallback_urls: vec![],
        },
        StoreEntry {
            name: "Nuvio Mobile (Phone / Tablet APK)".to_string(),
            pkg_id: "com.nuvio.mobile".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Official Nuvio mobile/tablet client from NuvioMedia/NuvioMobile GitHub releases.".to_string(),
            icon_url: "https://github.com/NuvioMedia.png?size=96".to_string(),
            initials: "NM".to_string(),
            download_url: "gh:NuvioMedia/NuvioMobile".to_string(),
            fallback_urls: vec![],
        },
        StoreEntry {
            name: "SmartTube (Ad-Free YouTube TV)".to_string(),
            pkg_id: "com.teamsmart.videomanager.tv".to_string(),
            version: "Latest Stable".to_string(),
            source: "Obtainium".to_string(),
            summary: "Ad-free 4K YouTube client with SponsorBlock, AFR, and full Jio remote D-pad support.".to_string(),
            icon_url: "https://raw.githubusercontent.com/yuliskov/SmartTube/master/smarttubetv/src/main/res/mipmap-xxxhdpi/app_icon.png".to_string(),
            initials: "ST".to_string(),
            download_url: "gh:yuliskov/SmartTube".to_string(),
            fallback_urls: vec![],
        },
        StoreEntry {
            name: "Aurora Store (Play Store Client)".to_string(),
            pkg_id: "com.aurora.store".to_string(),
            version: "v4.8.5".to_string(),
            source: "Aurora / Play".to_string(),
            summary: "Open-source Play Store client with anonymous login -- browse & install Play Store TV apps without Google Play Services.".to_string(),
            icon_url: "https://f-droid.org/repo/com.aurora.store/en-US/icon.png".to_string(),
            initials: "AU".to_string(),
            download_url: "aurora:official".to_string(),
            fallback_urls: vec!["fdroid:com.aurora.store".to_string()],
        },
        StoreEntry {
            name: "Obtainium (FOSS App Updater)".to_string(),
            pkg_id: "dev.imranr.obtainium".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Install & auto-update Android apps directly from GitHub, GitLab & F-Droid releases on your STB.".to_string(),
            icon_url: "https://raw.githubusercontent.com/ImranR98/Obtainium/main/assets/graphics/icon_small.png".to_string(),
            initials: "OB".to_string(),
            download_url: "gh:ImranR98/Obtainium".to_string(),
            fallback_urls: vec![],
        },
        StoreEntry {
            name: "Projectivy Launcher (Clean TV Home)".to_string(),
            pkg_id: "com.spocky.projengmenu".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Fast, customizable ad-free Android TV launcher with profiles and HDMI input shortcuts.".to_string(),
            icon_url: "https://github.com/spocky.png?size=96".to_string(),
            initials: "PL".to_string(),
            download_url: "gh:spocky/miproja1".to_string(),
            fallback_urls: vec![],
        },
        StoreEntry {
            name: "Nova Video Player".to_string(),
            pkg_id: "org.courville.nova".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Hardware-accelerated open-source media player with SMB/DLNA network share & subtitle support.".to_string(),
            icon_url: "https://f-droid.org/repo/org.courville.nova/en-US/icon.png".to_string(),
            initials: "NV".to_string(),
            download_url: "gh:nova-video-player/aos-AVP".to_string(),
            fallback_urls: vec!["fdroid:org.courville.nova".to_string()],
        },
        StoreEntry {
            name: "LocalSend (LAN File & APK Transfer)".to_string(),
            pkg_id: "org.localsend.localsend_app".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Send APKs, movies, and photos from your phone or PC to the Jio STB over local Wi-Fi.".to_string(),
            icon_url: "https://f-droid.org/repo/org.localsend.localsend_app/en-US/icon.png".to_string(),
            initials: "LS".to_string(),
            download_url: "gh:localsend/localsend".to_string(),
            fallback_urls: vec!["fdroid:org.localsend.localsend_app".to_string()],
        },
        StoreEntry {
            name: "NewPipe (Lightweight YouTube)".to_string(),
            pkg_id: "org.schabi.newpipe".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Lightweight privacy-friendly YouTube & PeerTube player without Google dependencies.".to_string(),
            icon_url: "https://f-droid.org/repo/org.schabi.newpipe/en-US/icon.png".to_string(),
            initials: "NP".to_string(),
            download_url: "gh:TeamNewPipe/NewPipe".to_string(),
            fallback_urls: vec!["fdroid:org.schabi.newpipe".to_string()],
        },
        StoreEntry {
            name: "Kodi Media Center".to_string(),
            pkg_id: "org.xbmc.kodi".to_string(),
            version: "Latest GitHub".to_string(),
            source: "Obtainium".to_string(),
            summary: "Full-featured 10-foot home theater hub for local media, IPTV, and streaming add-ons.".to_string(),
            icon_url: "https://f-droid.org/repo/org.xbmc.kodi/en-US/icon.png".to_string(),
            initials: "KO".to_string(),
            download_url: "gh:xbmc/xbmc".to_string(),
            fallback_urls: vec![],
        },
        StoreEntry {
            name: "F-Droid Official Client".to_string(),
            pkg_id: "org.fdroid.fdroid".to_string(),
            version: "Official Release".to_string(),
            source: "F-Droid".to_string(),
            summary: "Free and Open Source Android app repository client.".to_string(),
            icon_url: "https://f-droid.org/repo/org.fdroid.fdroid/en-US/icon.png".to_string(),
            initials: "FD".to_string(),
            download_url: "https://f-droid.org/F-Droid.apk".to_string(),
            fallback_urls: vec![],
        },
    ]
}

fn extract_github_slug(input: &str) -> Option<String> {
    let trimmed = input.trim().trim_end_matches('/');
    if let Some(rest) = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
    {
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
    let mut seen_pkgs: HashSet<String> = HashSet::new();
    let q_low = q.to_ascii_lowercase();

    if let Some(slug) = extract_github_slug(q) {
        let owner = slug.split('/').next().unwrap_or("");
        let repo_name = slug.split('/').nth(1).unwrap_or(&slug).to_string();
        return Ok(vec![StoreEntry {
            initials: make_initials(&repo_name),
            name: format!("{} (GitHub Release)", repo_name),
            pkg_id: slug.clone(),
            version: "Latest Release".to_string(),
            source: "Obtainium".to_string(),
            summary: format!("Fetch latest APK asset directly from https://github.com/{}", slug),
            icon_url: format!("https://github.com/{}.png?size=96", owner),
            download_url: format!("gh:{}", slug),
            fallback_urls: vec![],
        }]);
    }

    for item in curated_tv_essentials() {
        if item.name.to_ascii_lowercase().contains(&q_low)
            || item.pkg_id.to_ascii_lowercase().contains(&q_low)
        {
            seen_pkgs.insert(item.pkg_id.clone());
            results.push(item);
        }
    }

    let (play_res, gh_res, fd_res) = tokio::join!(
        search_aurora_play_catalog(&client, q),
        search_obtainium_github(&client, q),
        search_fdroid_catalog(&client, q),
    );

    if let Ok(play_items) = play_res {
        for item in play_items {
            if seen_pkgs.insert(item.pkg_id.clone()) {
                results.push(item);
            }
        }
    }

    if let Ok(gh_items) = gh_res {
        for item in gh_items {
            if seen_pkgs.insert(item.pkg_id.clone()) {
                results.push(item);
            }
        }
    }

    if let Ok(fd_items) = fd_res {
        for item in fd_items {
            if seen_pkgs.insert(item.pkg_id.clone()) {
                results.push(item);
            }
        }
    }

    if results.is_empty() {
        Err(format!(
            "No APKs found for '{}'. Try a broader app name or paste a GitHub repo URL (owner/repo).",
            q
        ))
    } else {
        Ok(results)
    }
}

fn format_downloads(dl: u64) -> String {
    if dl >= 1_000_000_000 {
        format!("{:.1}B+ downloads", dl as f64 / 1_000_000_000.0)
    } else if dl >= 1_000_000 {
        format!("{}M+ downloads", dl / 1_000_000)
    } else if dl >= 1_000 {
        format!("{}K+ downloads", dl / 1_000)
    } else if dl > 0 {
        format!("{} downloads", dl)
    } else {
        "Android APK".to_string()
    }
}

async fn search_aurora_play_catalog(client: &reqwest::Client, query: &str) -> Result<Vec<StoreEntry>, String> {
    let resp = client
        .get("https://ws75.aptoide.com/api/7/apps/search")
        .query(&[("query", query), ("limit", "14")])
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("Play catalog HTTP {}", resp.status()));
    }

    let body: AptoideSearchResp = resp.json().await.map_err(|e| e.to_string())?;
    let list = body.datalist.map(|d| d.list).unwrap_or_default();
    let mut out = Vec::new();

    for app in list {
        let Some(file) = app.file else { continue };
        let primary_opt = file.path.filter(|u| u.starts_with("http"));
        let alt_opt = file.path_alt.filter(|u| u.starts_with("http"));

        let mut mirrors: Vec<String> = Vec::new();
        if let Some(ref p) = primary_opt {
            mirrors.push(p.clone());
            if p.contains("pool.apk.aptoide.com") {
                mirrors.push(p.replace("pool.apk.aptoide.com", "pool.apk.aptoide.net"));
                mirrors.push(
                    p.replace("https://pool.apk.aptoide.com", "http://pool.apk.aptoide.net"),
                );
            }
        }
        if let Some(ref alt) = alt_opt {
            if !mirrors.contains(alt) {
                mirrors.push(alt.clone());
            }
        }
        // Add APKPure direct universal APK mirrors as resilient fallbacks if ISP blocks Aptoide pool
        mirrors.push(format!("https://d.apkpure.com/b/APK/{}?version=latest", app.package));
        mirrors.push(format!("https://d.apkpure.net/b/APK/{}?version=latest", app.package));

        let primary = mirrors.remove(0);

        let ver = file.vername.unwrap_or_else(|| "Latest".to_string());
        let size_mb = file
            .filesize
            .map(|b| format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)))
            .unwrap_or_default();

        let dl_str = app
            .stats
            .as_ref()
            .and_then(|s| s.downloads)
            .map(format_downloads)
            .unwrap_or_else(|| "Play Catalog APK".to_string());
        let rating_str = app
            .stats
            .as_ref()
            .and_then(|s| s.rating.as_ref())
            .and_then(|r| r.avg)
            .filter(|&r| r > 0.0)
            .map(|r| format!(" · ★ {:.1}", r))
            .unwrap_or_default();

        let summary = if size_mb.is_empty() {
            format!("v{} · {}{}", ver, dl_str, rating_str)
        } else {
            format!("v{} · {} · {}{}", ver, size_mb, dl_str, rating_str)
        };

        out.push(StoreEntry {
            initials: make_initials(&app.name),
            name: app.name,
            pkg_id: app.package,
            version: format!("v{}", ver),
            source: "Aurora / Play".to_string(),
            summary,
            icon_url: app.icon.unwrap_or_default(),
            download_url: primary,
            fallback_urls: mirrors,
        });
    }

    Ok(out)
}

async fn search_obtainium_github(client: &reqwest::Client, query: &str) -> Result<Vec<StoreEntry>, String> {
    let resp = client
        .get("https://api.github.com/search/repositories")
        .query(&[
            ("q", format!("{} android", query)),
            ("sort", "stars".to_string()),
            ("per_page", "10".to_string()),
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
            .unwrap_or_else(|| "GitHub Android release tracked via Obtainium".to_string());
        let avatar = repo.owner.and_then(|o| o.avatar_url).unwrap_or_default();
        out.push(StoreEntry {
            initials: make_initials(&repo.name),
            name: format!("{} ({}★)", repo.name, stars),
            pkg_id: repo.full_name.clone(),
            version: "GitHub Release".to_string(),
            source: "Obtainium".to_string(),
            summary: desc,
            icon_url: avatar,
            download_url: format!("gh:{}", repo.full_name),
            fallback_urls: vec![],
        });
    }
    Ok(out)
}

async fn search_fdroid_catalog(client: &reqwest::Client, query: &str) -> Result<Vec<StoreEntry>, String> {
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

    for app in data.apps.into_iter().take(6) {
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
            initials: make_initials(&app.name),
            name: app.name,
            pkg_id: pkg_id.clone(),
            version: "F-Droid".to_string(),
            source: "F-Droid".to_string(),
            summary: app.summary.unwrap_or_else(|| "Open-source Android APK package".to_string()),
            icon_url: format!("https://f-droid.org/repo/{}/en-US/icon.png", pkg_id),
            download_url: format!("fdroid:{}", pkg_id),
            fallback_urls: vec![],
        });
    }

    Ok(out)
}

/// Fetches an app icon from URL, resizes to 64x64 RGBA8, and returns raw RGBA bytes.
pub async fn fetch_icon_rgba(icon_url: &str) -> Option<(Vec<u8>, u32, u32)> {
    let url = icon_url.trim();
    if url.is_empty() || !url.starts_with("http") {
        return None;
    }
    let client = reqwest::Client::builder()
        .user_agent("FerroSTB/1.0.0")
        .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;

    let mut bytes = match client.get(url).send().await {
        Ok(r) if r.status().is_success() => r.bytes().await.ok()?,
        _ => {
            if url.contains("/en-US/icon.png") {
                let alt = url.replace("/en-US/icon.png", "/en/icon.png");
                let r = client.get(&alt).send().await.ok()?;
                if !r.status().is_success() {
                    return None;
                }
                r.bytes().await.ok()?
            } else {
                return None;
            }
        }
    };

    if bytes.is_empty() {
        return None;
    }
    let raw_vec = std::mem::take(&mut bytes).to_vec();
    tokio::task::spawn_blocking(move || {
        let img = image::load_from_memory(&raw_vec).ok()?;
        let resized = img
            .resize_exact(64, 64, image::imageops::FilterType::Triangle)
            .to_rgba8();
        let (w, h) = resized.dimensions();
        Some((resized.into_raw(), w, h))
    })
    .await
    .ok()
    .flatten()
}

fn score_apk_asset(filename: &str, stb_abi: &str) -> i32 {
    let low = filename.to_ascii_lowercase();
    if !low.ends_with(".apk") {
        return -10_000;
    }
    let mut score = 100;
    if low.contains("x86") {
        score -= 500;
    }
    if low.contains("universal")
        || (!low.contains("arm64") && !low.contains("armeabi") && !low.contains("v7a") && !low.contains("v8a"))
    {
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

async fn resolve_target_spec(
    client: &reqwest::Client,
    spec: &str,
    pkg_id: &str,
    stb_abi: &str,
) -> Result<(String, String), String> {
    if let Some(slug) = spec.strip_prefix("gh:") {
        resolve_github_apk_url(client, slug, stb_abi).await
    } else if let Some(fd_pkg) = spec.strip_prefix("fdroid:") {
        resolve_fdroid_apk_url(client, fd_pkg).await
    } else if spec == "aurora:official" {
        Ok((
            "https://www.auroraoss.com/files/AuroraStore/Release/AuroraStore-4.8.5.apk".to_string(),
            "AuroraStore-4.8.5.apk".to_string(),
        ))
    } else {
        let fname = spec
            .split('?')
            .next()
            .unwrap_or(spec)
            .split('/')
            .last()
            .filter(|s| s.ends_with(".apk"))
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("{}.apk", pkg_id));
        Ok((spec.to_string(), fname))
    }
}

async fn stream_and_verify_apk<F>(
    client: &reqwest::Client,
    direct_url: &str,
    app_name: &str,
    mirror_label: &str,
    on_progress: &mut F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(f32, String),
{
    let mut resp = client
        .get(direct_url)
        .send()
        .await
        .map_err(|e| format!("Connection error on {}: {}", mirror_label, e))?;

    if !resp.status().is_success() {
        return Err(format!("HTTP {} on {}", resp.status(), mirror_label));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    let mut downloaded: Vec<u8> = Vec::with_capacity(total_bytes.min(160 * 1024 * 1024) as usize);
    let mut last_reported: usize = 0;

    on_progress(0.10, format!("Downloading {} ({})...", app_name, mirror_label));

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Stream interrupted on {}: {}", mirror_label, e))?
    {
        downloaded.extend_from_slice(&chunk);

        // Verify ZIP/APK magic header as soon as first bytes arrive (catches ISP HTML block pages immediately)
        if downloaded.len() >= 4 && !downloaded.starts_with(b"PK\x03\x04") {
            return Err(format!(
                "Mirror {} returned non-APK content (likely blocked by ISP)",
                mirror_label
            ));
        }

        if downloaded.len() - last_reported >= 65_536
            || (total_bytes > 0 && downloaded.len() as u64 >= total_bytes)
        {
            last_reported = downloaded.len();
            let dl_mb = downloaded.len() as f64 / (1024.0 * 1024.0);
            if total_bytes > 0 {
                let ratio = (downloaded.len() as f32 / total_bytes as f32).clamp(0.0, 1.0);
                let tot_mb = total_bytes as f64 / (1024.0 * 1024.0);
                let pct = (ratio * 100.0).round() as u32;
                on_progress(
                    0.10 + ratio * 0.72,
                    format!(
                        "Downloading {} -- {:.1} / {:.1} MB ({}%) [{}]",
                        app_name, dl_mb, tot_mb, pct, mirror_label
                    ),
                );
            } else {
                on_progress(
                    0.45,
                    format!("Downloading {} -- {:.1} MB [{}]", app_name, dl_mb, mirror_label),
                );
            }
        }
    }

    if downloaded.len() < 4096 || !downloaded.starts_with(b"PK\x03\x04") {
        return Err(format!("Invalid or truncated APK from {}", mirror_label));
    }

    if !downloaded.windows(19).any(|w| w == b"AndroidManifest.xml") {
        return Err(format!(
            "Mirror {} served a split XAPK bundle instead of a standalone APK",
            mirror_label
        ));
    }

    Ok(downloaded)
}

pub async fn download_store_apk<F>(
    entry: &StoreEntry,
    stb_abi: &str,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(f32, String),
{
    let client = build_http_client()?;
    let runtime = assets::extract_adb_only().map_err(|e| e.to_string())?;
    let dl_dir = runtime.join("store_downloads");
    fs::create_dir_all(&dl_dir).map_err(|e| e.to_string())?;

    let mut candidate_specs = Vec::with_capacity(1 + entry.fallback_urls.len());
    candidate_specs.push(entry.download_url.clone());
    candidate_specs.extend(entry.fallback_urls.iter().cloned());

    let total_mirrors = candidate_specs.len();
    let mut last_err = String::from("No download mirrors available");

    for (idx, spec) in candidate_specs.iter().enumerate() {
        let mirror_label = format!("Mirror {}/{}", idx + 1, total_mirrors);
        on_progress(
            0.05,
            format!("Resolving {} ({})...", entry.name, mirror_label),
        );

        let (direct_url, filename) = match resolve_target_spec(&client, spec, &entry.pkg_id, stb_abi).await {
            Ok(pair) => pair,
            Err(e) => {
                last_err = e;
                continue;
            }
        };

        match stream_and_verify_apk(&client, &direct_url, &entry.name, &mirror_label, &mut on_progress).await {
            Ok(bytes) => {
                let safe_name: String = filename
                    .chars()
                    .map(|c| {
                        if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let dest = dl_dir.join(safe_name);
                fs::write(&dest, &bytes).map_err(|e| format!("Failed writing APK to disk: {}", e))?;
                return Ok(dest);
            }
            Err(e) => {
                last_err = e;
                if idx + 1 < total_mirrors {
                    on_progress(
                        0.06,
                        format!("{} unavailable -- failing over to Mirror {}/{}...", mirror_label, idx + 2, total_mirrors),
                    );
                }
            }
        }
    }

    Err(format!(
        "All {} download mirrors failed for {} (last error: {})",
        total_mirrors, entry.name, last_err
    ))
}

pub async fn download_and_sideload<F>(
    entry: StoreEntry,
    target: String,
    mut on_progress: F,
) -> Result<String, String>
where
    F: FnMut(f32, String),
{
    let target_c = target.clone();
    let stb_abi = tokio::task::spawn_blocking(move || {
        assets::extract_adb_only()
            .ok()
            .map(|dir| adb::adb_shell(&assets::adb_bin_path(&dir), &target_c, &["getprop", "ro.product.cpu.abilist"]))
            .unwrap_or_else(|| "armeabi-v7a".to_string())
    })
    .await
    .unwrap_or_else(|_| "armeabi-v7a".to_string());

    let apk_path = download_store_apk(&entry, &stb_abi, |p, msg| on_progress(p, msg)).await?;
    let app_name = entry.name.clone();

    on_progress(
        0.86,
        format!("Pushing & installing {} onto {} via wireless ADB...", app_name, target),
    );

    let res = tokio::task::spawn_blocking(move || {
        let dir = assets::extract_adb_only().map_err(|e| e.to_string())?;
        let adb_bin = assets::adb_bin_path(&dir);
        adb::install_apk_file(&adb_bin, &target, &apk_path)
            .map(|_| format!("Installed {} onto {}", app_name, target))
    })
    .await
    .unwrap_or_else(|e| Err(e.to_string()))?;

    on_progress(1.0, res.clone());
    Ok(res)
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

// ---------------------------------------------------------------------------
// Android TV vs Mobile Form-Factor Classifier & Official Kodi Mirror Resolver
// ---------------------------------------------------------------------------
pub fn classify_tv_form_factor(pkg_id: &str, title: &str, summary: &str) -> (&'static str, bool) {
    let pkg = pkg_id.trim().to_ascii_lowercase();
    let combined = format!("{} {} {}", pkg, title.to_ascii_lowercase(), summary.to_ascii_lowercase());

    // Known mobile-only packages that have dedicated Android TV counterparts
    const MOBILE_ONLY_PKGS: &[&str] = &[
        "com.netflix.mediaclient",
        "com.google.android.youtube",
        "com.google.android.apps.youtube.music",
        "com.amazon.avod.thirdpartyclient",
        "in.startv.hotstar",
        "com.jio.jioplay.tv",
        "com.graymatrix.did",
        "com.spotify.music",
    ];
    if MOBILE_ONLY_PKGS.iter().any(|&m| pkg == m) {
        return ("Phone / Touch", false);
    }

    // Known Android TV / 10-foot Leanback packages
    const KNOWN_TV_PKGS: &[&str] = &[
        "com.netflix.ninja",
        "com.sbox.leanback.netflix",
        "com.google.android.youtube.tv",
        "com.teamsmart.videomanager.tv",
        "org.xbmc.kodi",
        "org.courville.nova",
        "org.videolan.vlc",
        "com.stremio.one",
        "org.jellyfin.androidtv",
        "com.plexapp.android",
        "tv.twitch.android.app",
        "com.amazon.amazonvideo.livingroom",
        "in.startv.hotstar.dplus.tv",
        "com.zee5.tv",
        "com.sonyliv",
        "spocky.xlauncher",
        "com.wolf.google.lm",
        "org.localsend.localsend_app",
        "org.schabi.newpipe",
        "com.aurora.store",
        "org.fdroid.fdroid",
        "io.github.ylimit.droidbotapp",
    ];
    if KNOWN_TV_PKGS.iter().any(|&tv| pkg == tv) {
        return ("Android TV", true);
    }

    // Heuristic token match on package ID, title, and description
    let tv_tokens = [
        ".tv", ".leanback", ".androidtv", ".livingroom", ".stb", ".firetv", ".ninja",
        "android tv", "leanback", "10-foot", "smart tv", "for tv", "tv edition", "set-top",
    ];
    if tv_tokens.iter().any(|t| combined.contains(t)) {
        return ("Android TV", true);
    }

    ("Phone / Touch", false)
}

pub fn resolve_fallback_icon_url(pkg_id: &str, existing_url: &str) -> String {
    let trimmed = existing_url.trim();
    if !trimmed.is_empty() && trimmed.starts_with("http") {
        return trimmed.to_string();
    }
    match pkg_id.trim() {
        "org.xbmc.kodi" => "https://raw.githubusercontent.com/xbmc/xbmc/master/media/icon256x256.png".to_string(),
        "com.netflix.ninja" | "com.netflix.sv1" => "https://upload.wikimedia.org/wikipedia/commons/thumb/7/75/Netflix_icon.svg/256px-Netflix_icon.svg.png".to_string(),
        "com.teamsmart.videomanager.tv" => "https://raw.githubusercontent.com/yuliskov/SmartTube/master/smarttubetv/src/main/res/mipmap-xxxhdpi/app_icon.png".to_string(),
        _ => String::new(),
    }
}

/// Resolves the latest stable Android APK URL directly from mirrors.kodi.tv for `org.xbmc.kodi`.
pub fn resolve_kodi_mirror_urls(preferred_abi: &str) -> Vec<String> {
    let is_arm64 = preferred_abi.contains("arm64-v8a");
    let (subpath, abi_tag) = if is_arm64 {
        ("arm64-v8a", "arm64-v8a")
    } else {
        ("arm", "armeabi-v7a")
    };

    let mirrors = [
        format!("https://mirrors.kodi.tv/releases/android/{}/", subpath),
        format!("https://ftp.halifax.rwth-aachen.de/xbmc/releases/android/{}/", subpath),
    ];

    let mut urls = Vec::new();
    for base in &mirrors {
        if let Ok(resp) = reqwest::blocking::Client::builder()
            .user_agent("FerroSTB/1.2.0")
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .and_then(|c| c.get(base).send())
        {
            if let Ok(html) = resp.text() {
                // Find stable `kodi-<ver>-<Name>-<abi>.apk` (skip beta/rc/alpha)
                let mut candidates: Vec<String> = Vec::new();
                for part in html.split("href=\"") {
                    if let Some(end) = part.find('"') {
                        let href = &part[..end];
                        if href.starts_with("kodi-")
                            && href.ends_with(&format!("-{}.apk", abi_tag))
                            && !href.contains("_rc")
                            && !href.contains("_beta")
                            && !href.contains("_alpha")
                        {
                            candidates.push(href.to_string());
                        }
                    }
                }
                candidates.sort();
                if let Some(latest_apk) = candidates.last() {
                    urls.push(format!("{}{}", base, latest_apk));
                    urls.push(format!(
                        "https://ftp.halifax.rwth-aachen.de/xbmc/releases/android/{}/{}",
                        subpath, latest_apk
                    ));
                    break;
                }
            }
        }
    }

    // Verified static fallback (Kodi 21.3 Omega stable)
    if urls.is_empty() {
        urls.push(format!(
            "https://mirrors.kodi.tv/releases/android/{}/kodi-21.3-Omega-{}.apk",
            subpath, abi_tag
        ));
        urls.push(format!(
            "https://ftp.halifax.rwth-aachen.de/xbmc/releases/android/{}/kodi-21.3-Omega-{}.apk",
            subpath, abi_tag
        ));
    }
    urls
}
