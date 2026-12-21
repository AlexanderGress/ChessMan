//! Geöffnete Datenbanken: Partien im Speicher, Laden und Speichern.

use std::path::{Path, PathBuf};

use schach_formats::{pgn, text};
use schach_game::Game;

/// Art einer Datenbank (bestimmt Icon und ob direkt gespeichert werden kann).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbKind {
    Pgn,
    /// ChessBase (.cbh/.cbv): nur lesen, Speichern geht als PGN.
    ChessBase,
    /// Neue Partien, die noch zu keiner Datei gehören.
    Scratch,
}

impl DbKind {
    pub fn of(path: &Path) -> Self {
        if schach_chessbase::is_chessbase(path) {
            Self::ChessBase
        } else {
            Self::Pgn
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pgn => "PGN",
            Self::ChessBase => "ChessBase",
            Self::Scratch => "Neu",
        }
    }
}

/// Anzeigename einer Datenbankdatei (Dateiname ohne Endung).
pub fn display_name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Alle Datenbanken (PGN, vollständige CBH-Sätze, CBV) in `dir` und seinen
/// Unterordnern (bis Tiefe 4), sortiert. Versteckte Ordner werden übersprungen.
pub fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let hidden = p
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if p.is_dir() {
                if depth < 4 && !hidden {
                    walk(&p, depth + 1, out);
                }
                continue;
            }
            let ext = p
                .extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let wanted = match ext.as_str() {
                "pgn" => true,
                "cbh" | "cbv" => schach_chessbase::is_complete(&p),
                _ => false,
            };
            if wanted {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 0, &mut out);
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

/// Partienzahl schnell schätzen, ohne die Partien zu lesen (für den Organizer).
pub fn quick_count(path: &Path) -> Option<usize> {
    match DbKind::of(path) {
        DbKind::ChessBase => schach_chessbase::game_count(path),
        _ => {
            let bytes = std::fs::read(path).ok()?;
            let text = text::decode(&bytes);
            Some(
                text.lines()
                    .filter(|l| l.trim_start().starts_with("[Event "))
                    .count(),
            )
        }
    }
}

/// Eine geöffnete Datenbank.
pub struct Database {
    /// Eindeutige Kennung, solange das Programm läuft.
    pub id: usize,
    pub path: Option<PathBuf>,
    pub name: String,
    pub kind: DbKind,
    pub games: Vec<Game>,
    pub dirty: bool,
    /// Wird bei jeder Änderung erhöht (z. B. um Indizes neu aufzubauen).
    pub version: u64,
}

impl Database {
    pub fn scratch(id: usize) -> Self {
        Self {
            id,
            path: None,
            name: "Neue Partien".into(),
            kind: DbKind::Scratch,
            games: Vec::new(),
            dirty: false,
            version: 0,
        }
    }

    /// Datei laden. Gibt die Datenbank und einen Hinweis (Warnungen) zurück.
    pub fn load(id: usize, path: &Path) -> Result<(Self, Option<String>), String> {
        let kind = DbKind::of(path);
        let (games, note) = match kind {
            DbKind::ChessBase => {
                let imp = schach_chessbase::import(path)?;
                let note = imp
                    .warnings
                    .first()
                    .map(|w| format!("{} Warnungen (erste: {w})", imp.warnings.len()));
                (imp.games, note)
            }
            _ => {
                let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
                let file = pgn::read(&text::decode(&bytes));
                let note = file.warnings.first().map(|w| {
                    format!(
                        "{} Warnungen (erste: Partie {}: {})",
                        file.warnings.len(),
                        w.game,
                        w.message
                    )
                });
                (file.games, note)
            }
        };
        Ok((
            Self {
                id,
                path: Some(path.to_path_buf()),
                name: display_name(path),
                kind,
                games,
                dirty: false,
                version: 0,
            },
            note,
        ))
    }

    /// Kann direkt in die eigene Datei geschrieben werden?
    pub fn can_save_in_place(&self) -> bool {
        self.kind == DbKind::Pgn && self.path.is_some()
    }

    /// Als PGN nach `path` schreiben; danach ist die Datenbank diese PGN-Datei.
    pub fn save_as(&mut self, path: &Path) -> Result<(), String> {
        std::fs::write(path, pgn::write_all(&self.games))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.path = Some(path.to_path_buf());
        self.name = display_name(path);
        self.kind = DbKind::Pgn;
        self.dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_pgn() {
        let dir = std::env::temp_dir().join(format!("chessman-lib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Test.pgn");
        let mut db = Database::scratch(1);
        let mut g = Game::new();
        let m = schach_core::parse_san(g.current_position(), "e4").unwrap();
        g.play(&m);
        db.games.push(g);
        db.dirty = true;
        db.save_as(&path).unwrap();
        assert!(!db.dirty);
        assert_eq!(db.kind, DbKind::Pgn);
        assert_eq!(db.name, "Test");
        let (back, note) = Database::load(2, &path).unwrap();
        assert!(note.is_none());
        assert_eq!(back.games.len(), 1);
        assert_eq!(back.games[0].mainline().len(), 1);
        std::fs::write(dir.join("Kopie.cbh"), b"").unwrap();
        std::fs::create_dir_all(dir.join("Unter")).unwrap();
        std::fs::write(dir.join("Unter").join("B.PGN"), b"[Event \"x\"]\n1. e4 *\n").unwrap();
        let found = scan_folder(&dir);
        assert_eq!(
            found,
            vec![dir.join("Test.pgn"), dir.join("Unter").join("B.PGN")]
        );
        assert_eq!(quick_count(&dir.join("Unter").join("B.PGN")), Some(1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
