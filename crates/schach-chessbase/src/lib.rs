//! Import von ChessBase-Datenbanken (nur lesend).
//!
//! - `.cbh`: klassische ChessBase-Datenbank. Neben der `.cbh` müssen die
//!   übrigen Dateien des Satzes (`.cbg`, `.cba`, `.cbp`, `.cbt`, `.cbs` …) im
//!   selben Ordner liegen.
//! - `.cbv`: ChessBase-Archiv. Es wird in einen temporären Ordner entpackt,
//!   alle enthaltenen Datenbanken werden gelesen, danach wird der Ordner
//!   wieder gelöscht.
//!
//! Die eigentliche Dekodierung übernimmt das Crate `cbvault` (MIT). Jede
//! Partie wird dort als PGN exportiert und mit [`schach_formats::pgn`] in
//! unseren Variantenbaum übernommen. Die Originaldateien werden nie
//! verändert.

use std::path::{Path, PathBuf};

use cbvault::bridge::{Database, GameBuf};
use cbvault_format::archive::Archive;
use schach_formats::pgn;
use schach_game::Game;

/// Ergebnis eines Imports.
#[derive(Debug, Default)]
pub struct Import {
    pub games: Vec<Game>,
    /// Probleme mit einzelnen Partien (der Rest wurde trotzdem gelesen).
    pub warnings: Vec<String>,
}

/// Endungen, die [`import`] versteht (klein geschrieben).
pub const EXTENSIONS: [&str; 2] = ["cbh", "cbv"];

/// Ist `path` eine ChessBase-Datei, die [`import`] lesen kann?
pub fn is_chessbase(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Liegen die Dateien bei, ohne die eine `.cbh` nicht lesbar ist
/// (`.cbg` mit den Zügen, `.cbs` mit den Quellen)? Für `.cbv` immer `true`.
/// So werden einzelne Sicherungskopien („D4 - Copy.cbh“) übersprungen.
pub fn is_complete(path: &Path) -> bool {
    let is_cbh = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cbh"));
    !is_cbh
        || ["cbg", "cbs"]
            .iter()
            .all(|ext| sibling(path, ext).is_some())
}

/// Datei mit gleichem Namen und anderer Endung (Groß-/Kleinschreibung egal).
fn sibling(path: &Path, ext: &str) -> Option<PathBuf> {
    let stem = path.file_stem()?;
    let dir = path.parent()?;
    [ext.to_string(), ext.to_ascii_uppercase()]
        .iter()
        .map(|e| {
            let mut name = stem.to_os_string();
            name.push(".");
            name.push(e);
            dir.join(name)
        })
        .find(|p| p.is_file())
}

/// Anzahl der Partien, ohne sie zu dekodieren (nur `.cbh`).
pub fn game_count(path: &Path) -> Option<usize> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cbh"))
    {
        return None;
    }
    Database::open(path).ok().map(|db| db.records() as usize)
}

/// Datenbank (`.cbh`) oder Archiv (`.cbv`) vollständig einlesen.
pub fn import(path: &Path) -> Result<Import, String> {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("cbh") => import_cbh(path),
        Some("cbv") => import_cbv(path),
        _ => Err(format!(
            "{} ist keine ChessBase-Datenbank (.cbh/.cbv).",
            path.display()
        )),
    }
}

fn import_cbh(path: &Path) -> Result<Import, String> {
    let db = Database::open(path).map_err(|e| describe_open_error(path, &e.to_string()))?;
    let mut buf = GameBuf::new();
    let mut out = Import::default();
    for id in 1..=db.records() {
        let pgn_text = match db.game_pgn_with(id, &mut buf, true) {
            Ok(t) => t,
            Err(e) => {
                out.warnings.push(format!("Partie {id}: {e}"));
                continue;
            }
        };
        // Partien einzeln lesen, damit eine fehlerhafte die anderen nicht
        // beeinflusst und Warnungen die richtige Nummer tragen.
        let file = pgn::read(&pgn_text);
        for w in file.warnings {
            out.warnings.push(format!("Partie {id}: {}", w.message));
        }
        out.games.extend(file.games);
    }
    Ok(out)
}

fn describe_open_error(path: &Path, err: &str) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if err.contains("missing") {
        format!(
            "{name}: Datenbank unvollständig – zugehörige Dateien (.cbg, .cbs, …) fehlen ({err})."
        )
    } else {
        format!("{name}: {err}")
    }
}

fn import_cbv(path: &Path) -> Result<Import, String> {
    let archive = Archive::open(path).map_err(|e| format!("Archiv: {e}"))?;
    if archive.is_encrypted() {
        return Err("Passwortgeschützte Archive werden nicht unterstützt.".into());
    }
    let dir = TempDir::new()?;
    archive
        .extract(&dir.0)
        .map_err(|e| format!("Archiv entpacken: {e}"))?;
    let mut bases = Vec::new();
    collect_cbh(&dir.0, &mut bases);
    bases.sort();
    if bases.is_empty() {
        return Err("Das Archiv enthält keine ChessBase-Datenbank (.cbh).".into());
    }
    let mut out = Import::default();
    for base in bases {
        match import_cbh(&base) {
            Ok(part) => {
                out.games.extend(part.games);
                out.warnings.extend(part.warnings);
            }
            Err(e) => out.warnings.push(e),
        }
    }
    Ok(out)
}

fn collect_cbh(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_cbh(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cbh")) {
            out.push(p);
        }
    }
}

/// Temporärer Ordner, der beim Verlassen gelöscht wird.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("ChessMan-cbv-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("Temporärer Ordner: {e}"))?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert!(is_chessbase(Path::new("C:/x/D4.cbh")));
        assert!(is_chessbase(Path::new("Open.CBV")));
        assert!(!is_chessbase(Path::new("a.pgn")));
        assert!(import(Path::new("a.pgn")).is_err());
    }

    #[test]
    fn incomplete_sets() {
        let dir = std::env::temp_dir().join(format!("chessman-cb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["A.cbh", "A.cbg", "A.cbs", "B - Copy.cbh", "C.cbh", "C.cbg"] {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        assert!(is_complete(&dir.join("A.cbh")));
        assert!(!is_complete(&dir.join("B - Copy.cbh")));
        assert!(!is_complete(&dir.join("C.cbh")));
        assert!(is_complete(&dir.join("Archiv.cbv")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_database() {
        let err = import(Path::new("/gibt/es/nicht.cbh")).unwrap_err();
        assert!(err.contains("nicht.cbh"), "{err}");
    }

    /// Echte Datenbanken: `SCHACH_TEST_CBH=/pfad/zum/Ordner cargo test`
    /// liest alle .cbh/.cbv darin und verlangt fehlerfreie Partien.
    #[test]
    fn real_databases() {
        let Some(dir) = std::env::var_os("SCHACH_TEST_CBH") else {
            return;
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| is_chessbase(p))
            .collect();
        files.sort();
        let mut total = 0;
        for f in files {
            match import(&f) {
                Ok(imp) => {
                    eprintln!(
                        "{}: {} Partien, {} Warnungen",
                        f.display(),
                        imp.games.len(),
                        imp.warnings.len()
                    );
                    assert!(imp.warnings.is_empty(), "{:?}", imp.warnings);
                    assert!(!imp.games.is_empty());
                    total += imp.games.len();
                }
                Err(e) => eprintln!("{}: {e}", f.display()),
            }
        }
        assert!(total > 0);
    }
}
