//! Dauerhafte Einstellungen (Engines und ihre Optionen).
//!
//! Gespeichert als TOML unter `%APPDATA%\ChessMan\settings.toml` (Windows)
//! bzw. `~/.config/ChessMan/settings.toml` (Linux).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EngineConfig {
    pub name: String,
    pub path: PathBuf,
    /// Vom Standard abweichende UCI-Optionen (Name → Wert).
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

impl EngineConfig {
    /// Grafikkarten-Engine (Lc0 / Leela)?
    pub fn is_gpu(&self) -> bool {
        let n = self.name.to_lowercase();
        n.contains("lc0") || n.contains("leela")
    }
}

/// Analyseplatz: je eine vorausgewählte CPU- und GPU-Engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Cpu,
    Gpu,
}

impl Slot {
    pub const ALL: [Slot; 2] = [Slot::Cpu, Slot::Gpu];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Slot::Cpu => "CPU-Engine",
            Slot::Gpu => "GPU-Engine",
        }
    }
}

fn default_cpu_color() -> [u8; 3] {
    [0x1e, 0x88, 0xe5] // Blau
}

fn default_gpu_color() -> [u8; 3] {
    [0xff, 0x8f, 0x00] // Orange
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub engines: Vec<EngineConfig>,
    /// Index der vorausgewählten CPU-Engine.
    #[serde(default)]
    pub cpu_engine: Option<usize>,
    /// Index der vorausgewählten GPU-Engine.
    #[serde(default)]
    pub gpu_engine: Option<usize>,
    /// Farbe der CPU-Engine (Pfeil und Kennzeichnung), RGB.
    #[serde(default = "default_cpu_color")]
    pub cpu_color: [u8; 3],
    /// Farbe der GPU-Engine, RGB.
    #[serde(default = "default_gpu_color")]
    pub gpu_color: [u8; 3],
    /// Besten Zug der Engines als Pfeil aufs Brett zeichnen.
    #[serde(default = "yes")]
    pub show_arrows: bool,
    /// Datenbanken im Organizer (in dieser Reihenfolge).
    #[serde(default)]
    pub databases: Vec<DbEntry>,
    /// Eröffnungsfenster im Brett-Reiter zeigen.
    #[serde(default = "yes")]
    pub show_explorer: bool,
    /// Quelle im Eröffnungsfenster.
    #[serde(default)]
    pub explorer_source: ExplorerSource,
    /// Bedenkzeiten für „Lichess-Partien“ (Lichess-Namen).
    #[serde(default = "default_speeds")]
    pub explorer_speeds: Vec<String>,
    /// Elo-Gruppen für „Lichess-Partien“ (Untergrenzen).
    #[serde(default = "default_ratings")]
    pub explorer_ratings: Vec<u32>,
    /// Persönlicher Lichess-API-Token (ohne besondere Rechte) für den Explorer.
    #[serde(default)]
    pub lichess_token: String,
    /// Ältere Versionen kannten nur eine Engine; wird beim Laden übernommen.
    #[serde(default, skip_serializing)]
    active_engine: Option<usize>,
}

/// Quelle des Eröffnungsfensters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExplorerSource {
    /// Meisterpartien (Lichess-Explorer).
    #[default]
    Masters,
    /// Partien auf Lichess.
    Lichess,
    /// Die Datenbank der angezeigten Partie (offline).
    Database,
}

fn default_speeds() -> Vec<String> {
    ["blitz", "rapid", "classical"].map(String::from).to_vec()
}

fn default_ratings() -> Vec<u32> {
    vec![1800, 2000, 2200, 2500]
}

/// Eine gemerkte Datenbank im Organizer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbEntry {
    pub path: PathBuf,
    /// Anzahl Partien beim letzten Öffnen (für die Anzeige im Organizer).
    #[serde(default)]
    pub games: Option<usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            engines: Vec::new(),
            cpu_engine: None,
            gpu_engine: None,
            cpu_color: default_cpu_color(),
            gpu_color: default_gpu_color(),
            show_arrows: true,
            databases: Vec::new(),
            show_explorer: true,
            explorer_source: ExplorerSource::default(),
            explorer_speeds: default_speeds(),
            explorer_ratings: default_ratings(),
            lichess_token: String::new(),
            active_engine: None,
        }
    }
}

impl Settings {
    pub fn file() -> Option<PathBuf> {
        let base = if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        }?;
        Some(base.join("ChessMan").join("settings.toml"))
    }

    pub fn load() -> Self {
        let mut s: Settings = Self::file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        s.normalize();
        s
    }

    pub fn save(&self) -> Result<(), String> {
        let file = Self::file().ok_or("Kein Ordner für Einstellungen gefunden")?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(file, text).map_err(|e| e.to_string())
    }

    /// Datenbank im Organizer merken (falls noch nicht vorhanden) und die
    /// Partienzahl aktualisieren. Gibt `true` zurück, wenn sich etwas geändert hat.
    pub fn remember_database(&mut self, path: &std::path::Path, games: Option<usize>) -> bool {
        match self.databases.iter_mut().find(|d| d.path == path) {
            Some(d) => {
                let changed = games.is_some() && d.games != games;
                if changed {
                    d.games = games;
                }
                changed
            }
            None => {
                self.databases.push(DbEntry {
                    path: path.to_path_buf(),
                    games,
                });
                true
            }
        }
    }

    pub fn slot_color(&self, slot: Slot) -> [u8; 3] {
        match slot {
            Slot::Cpu => self.cpu_color,
            Slot::Gpu => self.gpu_color,
        }
    }

    pub fn slot_color_mut(&mut self, slot: Slot) -> &mut [u8; 3] {
        match slot {
            Slot::Cpu => &mut self.cpu_color,
            Slot::Gpu => &mut self.gpu_color,
        }
    }

    pub fn slot(&self, slot: Slot) -> Option<usize> {
        match slot {
            Slot::Cpu => self.cpu_engine,
            Slot::Gpu => self.gpu_engine,
        }
    }

    pub fn set_slot(&mut self, slot: Slot, engine: Option<usize>) {
        match slot {
            Slot::Cpu => self.cpu_engine = engine,
            Slot::Gpu => self.gpu_engine = engine,
        }
    }

    /// Engine, die für diesen Platz vorausgewählt ist.
    pub fn slot_config(&self, slot: Slot) -> Option<&EngineConfig> {
        self.slot(slot).and_then(|i| self.engines.get(i))
    }

    /// Ungültige Zuordnungen entfernen und freie Plätze sinnvoll belegen
    /// (Lc0 → GPU, andere → CPU).
    pub fn normalize(&mut self) {
        let n = self.engines.len();
        for slot in Slot::ALL {
            if self.slot(slot).is_some_and(|i| i >= n) {
                self.set_slot(slot, None);
            }
        }
        if let Some(old) = self.active_engine.take().filter(|&i| i < n)
            && self.cpu_engine.is_none()
            && self.gpu_engine.is_none()
        {
            let slot = if self.engines[old].is_gpu() {
                Slot::Gpu
            } else {
                Slot::Cpu
            };
            self.set_slot(slot, Some(old));
        }
        for i in 0..n {
            self.fill_free_slot(i);
        }
    }

    fn fill_free_slot(&mut self, i: usize) {
        let slot = if self.engines[i].is_gpu() {
            Slot::Gpu
        } else {
            Slot::Cpu
        };
        if self.slot(slot).is_none() {
            self.set_slot(slot, Some(i));
        }
    }

    /// Engine hinzufügen; belegt den passenden Platz, falls er frei ist.
    pub fn add_engine(&mut self, cfg: EngineConfig) -> usize {
        self.engines.push(cfg);
        let i = self.engines.len() - 1;
        self.fill_free_slot(i);
        i
    }

    /// Engine entfernen und die Platz-Zuordnungen anpassen.
    pub fn remove_engine(&mut self, i: usize) {
        if i >= self.engines.len() {
            return;
        }
        self.engines.remove(i);
        for slot in Slot::ALL {
            let new = match self.slot(slot) {
                Some(j) if j == i => None,
                Some(j) if j > i => Some(j - 1),
                other => other,
            };
            self.set_slot(slot, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn toml_rundlauf() {
        let mut s = Settings::default();
        s.engines.push(EngineConfig {
            name: "Stockfish 17".into(),
            path: PathBuf::from(r"C:\Users\x\Documents\stockfish\stockfish.exe"),
            options: [("Threads".to_string(), "7".to_string())].into(),
        });
        assert!(s.remember_database(Path::new(r"C:\Analysen\D4.cbh"), Some(21)));
        assert!(s.remember_database(Path::new("x.pgn"), None));
        assert!(!s.remember_database(Path::new("x.pgn"), None));
        assert!(s.remember_database(Path::new("x.pgn"), Some(3)));
        let text = toml::to_string_pretty(&s).unwrap();
        let back: Settings = toml::from_str(&text).unwrap();
        assert_eq!(back.engines, s.engines);
        assert_eq!(back.databases, s.databases);
        assert_eq!(back.databases[1].games, Some(3));
    }

    fn cfg(name: &str) -> EngineConfig {
        EngineConfig {
            name: name.into(),
            path: PathBuf::from(name),
            options: Default::default(),
        }
    }

    #[test]
    fn plaetze_werden_belegt_und_nachgefuehrt() {
        let mut s = Settings::default();
        s.add_engine(cfg("Stockfish 19"));
        s.add_engine(cfg("Lc0 v0.32.1"));
        s.add_engine(cfg("Komodo"));
        assert_eq!((s.cpu_engine, s.gpu_engine), (Some(0), Some(1)));
        s.remove_engine(0);
        assert_eq!((s.cpu_engine, s.gpu_engine), (None, Some(0)));
        s.normalize();
        assert_eq!(
            s.cpu_engine,
            Some(1),
            "Komodo rückt auf den freien CPU-Platz"
        );
    }

    #[test]
    fn alte_einstellungen_werden_uebernommen() {
        let text = "active_engine = 1\n[[engines]]\nname = \"Stockfish 17\"\npath = \"a\"\n[[engines]]\nname = \"Lc0 v0.31\"\npath = \"b\"\n";
        let mut s: Settings = toml::from_str(text).unwrap();
        s.normalize();
        assert_eq!((s.cpu_engine, s.gpu_engine), (Some(0), Some(1)));
        assert!(!toml::to_string(&s).unwrap().contains("active_engine"));
    }
}
