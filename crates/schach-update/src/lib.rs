//! Engine-Updates: neueste Version von Stockfish und Lc0 auf GitHub finden,
//! passende Windows-Version herunterladen und entpacken.
//!
//! Neue Versionen werden immer in einen eigenen Ordner entpackt; vorhandene
//! Installationen bleiben unangetastet.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Deserialize;

/// Unterstützte Engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineFamily {
    Stockfish,
    Lc0,
}

impl EngineFamily {
    pub const ALL: [EngineFamily; 2] = [EngineFamily::Stockfish, EngineFamily::Lc0];

    pub fn display_name(self) -> &'static str {
        match self {
            EngineFamily::Stockfish => "Stockfish",
            EngineFamily::Lc0 => "Lc0 (Leela Chess Zero)",
        }
    }

    /// GitHub-Repository mit den offiziellen Releases.
    pub fn repo(self) -> &'static str {
        match self {
            EngineFamily::Stockfish => "official-stockfish/Stockfish",
            EngineFamily::Lc0 => "LeelaChessZero/lc0",
        }
    }

    /// Gehört eine Engine (Name laut `id name` oder Dateiname) zu dieser Familie?
    pub fn matches(self, engine_name: &str) -> bool {
        let n = engine_name.to_lowercase();
        match self {
            EngineFamily::Stockfish => n.contains("stockfish"),
            EngineFamily::Lc0 => n.contains("lc0") || n.contains("leela"),
        }
    }

    fn is_executable(self, file_name: &str) -> bool {
        let n = file_name.to_lowercase();
        let exe = if cfg!(windows) {
            n.ends_with(".exe")
        } else {
            !n.contains('.')
        };
        exe && match self {
            EngineFamily::Stockfish => n.starts_with("stockfish"),
            EngineFamily::Lc0 => n.starts_with("lc0"),
        }
    }
}

#[derive(Debug)]
pub enum UpdateError {
    Network(String),
    NoAsset,
    Io(std::io::Error),
    Zip(String),
    NoExecutable,
    Cancelled,
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UpdateError::Network(e) => write!(f, "Netzwerkfehler: {e}"),
            UpdateError::NoAsset => write!(
                f,
                "Keine passende Datei für dieses System im Release gefunden"
            ),
            UpdateError::Io(e) => write!(f, "Dateifehler: {e}"),
            UpdateError::Zip(e) => write!(f, "Archiv konnte nicht entpackt werden: {e}"),
            UpdateError::NoExecutable => write!(f, "Im Archiv wurde kein Engine-Programm gefunden"),
            UpdateError::Cancelled => write!(f, "Abgebrochen"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<std::io::Error> for UpdateError {
    fn from(e: std::io::Error) -> Self {
        UpdateError::Io(e)
    }
}

impl From<ureq::Error> for UpdateError {
    fn from(e: ureq::Error) -> Self {
        UpdateError::Network(e.to_string())
    }
}

/// Ein Release auf GitHub.
#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub html_url: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    /// Veröffentlichungsdatum als `JJJJ-MM-TT`.
    pub fn date(&self) -> &str {
        self.published_at
            .as_deref()
            .map_or("", |d| &d[..d.len().min(10)])
    }
}

/// Eine herunterladbare Datei eines Releases.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    pub browser_download_url: String,
}

impl Asset {
    /// Kurzbezeichnung der Variante, z. B. `onnx-dml` oder `x86-64-universal`.
    pub fn variant(&self) -> String {
        let stem = self.name.trim_end_matches(".zip");
        match stem.find("windows-") {
            Some(p) => stem[p + "windows-".len()..].to_string(),
            None => stem.to_string(),
        }
    }
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent("ChessMan-Engine-Updater")
        .timeout_connect(Some(Duration::from_secs(20)))
        .build()
        .into()
}

/// Basisadresse der GitHub-API (für Tests über `CHESSMAN_GITHUB_API` änderbar).
fn api_base() -> String {
    std::env::var("CHESSMAN_GITHUB_API").unwrap_or_else(|_| "https://api.github.com".into())
}

/// Neuestes offizielles Release einer Engine abfragen.
pub fn latest_release(family: EngineFamily) -> Result<Release, UpdateError> {
    let url = format!("{}/repos/{}/releases/latest", api_base(), family.repo());
    let mut resp = agent()
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()?;
    let text = resp.body_mut().read_to_string()?;
    serde_json::from_str(&text)
        .map_err(|e| UpdateError::Network(format!("Antwort nicht lesbar: {e}")))
}

/// Dateien des Releases, die auf diesem System laufen, beste zuerst.
pub fn suitable_assets(family: EngineFamily, release: &Release) -> Vec<Asset> {
    let mut out: Vec<Asset> = release
        .assets
        .iter()
        .filter(|a| {
            let n = a.name.to_lowercase();
            n.ends_with(".zip")
                && n.contains("windows")
                && match family {
                    EngineFamily::Stockfish => n.contains("x86-64"),
                    EngineFamily::Lc0 => n.starts_with("lc0"),
                }
        })
        .cloned()
        .collect();
    out.sort_by_key(|a| asset_rank(family, &a.name));
    out
}

/// Sortierschlüssel: kleiner = bevorzugt.
fn asset_rank(family: EngineFamily, name: &str) -> u32 {
    let n = name.to_lowercase();
    match family {
        EngineFamily::Stockfish => {
            // Neuere Releases: eine "universal"-Version, die die CPU selbst erkennt.
            if n.contains("universal") {
                return 0;
            }
            // Ältere Releases: eine Datei je Befehlssatz; die beste nehmen, die die CPU kann.
            let tiers: [(&str, bool); 6] = [
                ("vnni512", cpu::has("vnni512")),
                ("avx512", cpu::has("avx512")),
                ("bmi2", cpu::has("bmi2")),
                ("avx2", cpu::has("avx2")),
                ("sse41-popcnt", cpu::has("sse41-popcnt")),
                ("x86-64.zip", true),
            ];
            for (i, (key, ok)) in tiers.iter().enumerate() {
                if n.contains(key) {
                    return if *ok { 1 + i as u32 } else { 100 + i as u32 };
                }
            }
            50
        }
        EngineFamily::Lc0 => {
            // DirectML läuft auf jeder DirectX-12-Grafikkarte (NVIDIA, AMD, Intel).
            const ORDER: [&str; 8] = [
                "onnx-dml",
                "cuda12.zip",
                "cudnn.zip",
                "cuda11.zip",
                "onnx-trt",
                "cpu-dnnl",
                "cpu-openblas",
                "nodll",
            ];
            ORDER
                .iter()
                .position(|k| n.contains(k))
                .map_or(50, |p| p as u32)
        }
    }
}

mod cpu {
    #[cfg(target_arch = "x86_64")]
    pub fn has(level: &str) -> bool {
        use std::arch::is_x86_feature_detected as f;
        match level {
            "vnni512" => f!("avx512vnni") && f!("avx512bw") && f!("avx512vl"),
            "avx512" => f!("avx512f") && f!("avx512bw"),
            "bmi2" => f!("bmi2") && f!("avx2"),
            "avx2" => f!("avx2"),
            "sse41-popcnt" => f!("sse4.1") && f!("popcnt"),
            _ => true,
        }
    }

    #[cfg(not(target_arch = "x86_64"))]
    pub fn has(_: &str) -> bool {
        false
    }
}

/// Versionsnummer aus Text lesen: `sf_17.1` → [17, 1], `Lc0 v0.31.2` → [0, 31, 2].
/// Entwicklerversionen (`dev`) haben keine vergleichbare Nummer.
pub fn version_of(text: &str) -> Option<Vec<u32>> {
    if text.to_lowercase().contains("dev") {
        return None;
    }
    // Erstes Wort (getrennt durch Leerzeichen, _ oder -), das mit einer Ziffer
    // beginnt, ggf. nach einem "v". So zählt die 0 in "Lc0" nicht.
    let word = text
        .split(|c: char| c.is_whitespace() || c == '_' || c == '-')
        .map(|w| w.strip_prefix(['v', 'V']).unwrap_or(w))
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))?;
    let end = word
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(word.len());
    let nums: Vec<u32> = word[..end]
        .split('.')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    (!nums.is_empty()).then_some(nums)
}

/// Ist `latest` neuer als die installierte Version? `None` = nicht vergleichbar.
pub fn is_newer(latest_tag: &str, installed: &str) -> Option<bool> {
    let mut a = version_of(latest_tag)?;
    let mut b = version_of(installed)?;
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    Some(a > b)
}

/// Fortschritt beim Herunterladen: (geladen, gesamt).
pub type Progress<'a> = &'a (dyn Fn(u64, u64) + Sync);

/// Datei herunterladen und in `target_root/<Dateiname ohne .zip>/` entpacken.
/// Gibt den Pfad zur Engine-Programmdatei zurück.
pub fn download_and_install(
    family: EngineFamily,
    asset: &Asset,
    target_root: &Path,
    progress: Progress<'_>,
    cancel: &AtomicBool,
) -> Result<PathBuf, UpdateError> {
    std::fs::create_dir_all(target_root)?;
    let stem = asset.name.trim_end_matches(".zip");
    let dest = target_root.join(sanitize(stem));
    let zip_path = target_root.join(format!("{}.zip.part", sanitize(stem)));

    let result = (|| {
        download(
            &asset.browser_download_url,
            asset.size,
            &zip_path,
            progress,
            cancel,
        )?;
        if dest.exists() {
            std::fs::remove_dir_all(&dest)?;
        }
        extract(&zip_path, &dest)?;
        find_executable(family, &dest).ok_or(UpdateError::NoExecutable)
    })();
    let _ = std::fs::remove_file(&zip_path);
    if result.is_err() && matches!(result, Err(UpdateError::Cancelled)) {
        let _ = std::fs::remove_dir_all(&dest);
    }
    result
}

fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn download(
    url: &str,
    expected: u64,
    to: &Path,
    progress: Progress<'_>,
    cancel: &AtomicBool,
) -> Result<(), UpdateError> {
    let resp = agent().get(url).call()?;
    let total = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .unwrap_or(expected);
    let mut reader = resp.into_body().into_reader();
    let mut file = File::create(to)?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(UpdateError::Cancelled);
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        progress(done, total);
    }
    file.flush()?;
    if total > 0 && done != total {
        return Err(UpdateError::Network(format!(
            "Download unvollständig ({done} von {total} Bytes)"
        )));
    }
    Ok(())
}

/// Zip-Archiv entpacken. Pfade, die aus dem Zielordner herausführen würden,
/// werden übersprungen.
pub fn extract(zip_path: &Path, dest: &Path) -> Result<(), UpdateError> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| UpdateError::Zip(e.to_string()))?;
    std::fs::create_dir_all(dest)?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| UpdateError::Zip(e.to_string()))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = File::create(&out)?;
        std::io::copy(&mut entry, &mut f)?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

/// Engine-Programm im entpackten Ordner suchen (bis zu drei Ebenen tief).
pub fn find_executable(family: EngineFamily, dir: &Path) -> Option<PathBuf> {
    find_file(dir, 3, &|name| family.is_executable(name))
}

/// Netz-Datei für Lc0 (`*.pb.gz`, `*.pb`, `*.onnx`) im Ordner suchen.
pub fn find_weights(dir: &Path) -> Option<PathBuf> {
    find_file(dir, 2, &|name| {
        let n = name.to_lowercase();
        n.ends_with(".pb.gz") || n.ends_with(".pb") || n.ends_with(".onnx")
    })
}

fn find_file(dir: &Path, depth: u32, pred: &dyn Fn(&str) -> bool) -> Option<PathBuf> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    let mut subdirs = Vec::new();
    for e in entries {
        let path = e.path();
        if path.is_dir() {
            subdirs.push(path);
        } else if pred(&e.file_name().to_string_lossy()) {
            return Some(path);
        }
    }
    if depth == 0 {
        return None;
    }
    subdirs
        .into_iter()
        .find_map(|d| find_file(&d, depth - 1, pred))
}

/// Standardordner für heruntergeladene Engines:
/// `%LOCALAPPDATA%\ChessMan\engines` bzw. `~/.local/share/ChessMan/engines`.
pub fn default_install_root() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    }?;
    Some(base.join("ChessMan").join("engines"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(names: &[&str]) -> Release {
        Release {
            tag_name: "x".into(),
            name: None,
            published_at: Some("2026-09-05T10:00:00Z".into()),
            html_url: String::new(),
            assets: names
                .iter()
                .map(|n| Asset {
                    name: n.to_string(),
                    size: 1,
                    browser_download_url: format!("http://x/{n}"),
                })
                .collect(),
        }
    }

    #[test]
    fn versionen_vergleichen() {
        assert_eq!(version_of("sf_17.1"), Some(vec![17, 1]));
        assert_eq!(version_of("Stockfish 19"), Some(vec![19]));
        assert_eq!(version_of("Lc0 v0.31.2"), Some(vec![0, 31, 2]));
        assert_eq!(version_of("Stockfish dev-20250101-abc"), None);
        assert_eq!(is_newer("sf_19", "Stockfish 17.1"), Some(true));
        assert_eq!(is_newer("sf_17.1", "Stockfish 17.1"), Some(false));
        assert_eq!(is_newer("sf_17", "Stockfish 17.0"), Some(false));
        assert_eq!(is_newer("v0.32.1", "Lc0 v0.31.2"), Some(true));
        assert_eq!(is_newer("v0.32.1", "Stockfish dev-2025"), None);
    }

    #[test]
    fn stockfish_universal_wird_gewaehlt() {
        let r = release(&[
            "stockfish-linux-x86-64-universal.tar.gz",
            "stockfish-windows-arm64-universal.zip",
            "stockfish-windows-x86-64-universal.zip",
            "stockfish-android-arm64-universal.tar.gz",
        ]);
        let a = suitable_assets(EngineFamily::Stockfish, &r);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].name, "stockfish-windows-x86-64-universal.zip");
        assert_eq!(a[0].variant(), "x86-64-universal");
    }

    #[test]
    fn lc0_varianten() {
        let r = release(&[
            "lc0-v0.32.1-android.apk",
            "lc0-v0.32.1-windows-cpu-dnnl.zip",
            "lc0-v0.32.1-windows-gpu-nvidia-cuda12-nodll.zip",
            "lc0-v0.32.1-windows-gpu-nvidia-cuda12.zip",
            "lc0-v0.32.1-windows-onnx-dml.zip",
        ]);
        let a = suitable_assets(EngineFamily::Lc0, &r);
        assert_eq!(a.len(), 4);
        assert_eq!(a[0].variant(), "onnx-dml");
        assert_eq!(a[1].variant(), "gpu-nvidia-cuda12");
        assert_eq!(a.last().unwrap().variant(), "gpu-nvidia-cuda12-nodll");
    }

    #[test]
    fn engine_namen_zuordnen() {
        assert!(EngineFamily::Stockfish.matches("Stockfish 17.1"));
        assert!(EngineFamily::Lc0.matches("Lc0 v0.31.2"));
        assert!(!EngineFamily::Lc0.matches("Stockfish 17"));
    }

    #[test]
    fn release_json_lesen() {
        let json = r#"{"tag_name":"sf_19","name":"Stockfish 19","published_at":"2026-09-05T12:00:00Z",
            "html_url":"https://github.com/official-stockfish/Stockfish/releases/tag/sf_19",
            "assets":[{"name":"stockfish-windows-x86-64-universal.zip","size":81474355,
            "browser_download_url":"https://github.com/official-stockfish/Stockfish/releases/download/sf_19/stockfish-windows-x86-64-universal.zip","other":1}]}"#;
        let r: Release = serde_json::from_str(json).unwrap();
        assert_eq!(r.date(), "2026-09-05");
        assert_eq!(r.assets[0].size, 81474355);
    }
}
