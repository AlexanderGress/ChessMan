//! Fenster „Engine-Updates“: neueste Stockfish- und Lc0-Versionen suchen und einrichten.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, RichText, Ui};
use schach_engine::{Engine, EngineOption};
use schach_update::{
    Asset, EngineFamily, Release, default_install_root, download_and_install, find_weights,
    is_newer, latest_release, suitable_assets,
};

use crate::settings::{EngineConfig, Settings};

/// Eine fertig installierte Engine-Version.
pub struct Installed {
    pub family: EngineFamily,
    pub exe: PathBuf,
    pub name: String,
    pub options: Vec<EngineOption>,
    /// Netz-Datei im neuen Ordner (nur Lc0).
    pub weights: Option<PathBuf>,
}

#[derive(Default)]
struct Job {
    progress: Mutex<(u64, u64)>,
    result: Mutex<Option<Result<Installed, String>>>,
    cancel: AtomicBool,
}

type CheckSlot = Arc<Mutex<Option<Result<Release, String>>>>;

struct Row {
    family: EngineFamily,
    check: Option<CheckSlot>,
    release: Option<Result<Release, String>>,
    assets: Vec<Asset>,
    selected: usize,
    job: Option<Arc<Job>>,
    message: Option<String>,
}

impl Row {
    fn new(family: EngineFamily) -> Self {
        Self {
            family,
            check: None,
            release: None,
            assets: Vec::new(),
            selected: 0,
            job: None,
            message: None,
        }
    }
}

pub struct Updater {
    pub open: bool,
    rows: Vec<Row>,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            open: false,
            rows: EngineFamily::ALL.into_iter().map(Row::new).collect(),
        }
    }
}

impl Updater {
    pub fn open(&mut self, ctx: &egui::Context) {
        self.open = true;
        for row in &mut self.rows {
            if row.release.is_none() && row.check.is_none() {
                start_check(row, ctx);
            }
        }
    }

    /// Fenster zeichnen. Gibt eine fertig installierte Engine zurück, die in
    /// die Einstellungen übernommen werden soll.
    pub fn show(&mut self, ctx: &egui::Context, settings: &Settings) -> Option<Installed> {
        let mut finished = None;
        // Hintergrundarbeiten abholen (auch bei geschlossenem Fenster)
        for row in &mut self.rows {
            let checked = row
                .check
                .as_ref()
                .and_then(|slot| slot.lock().unwrap().take());
            if let Some(res) = checked {
                if let Ok(rel) = &res {
                    row.assets = suitable_assets(row.family, rel);
                    row.selected = preferred_asset(row.family, &row.assets, settings);
                }
                row.release = Some(res);
                row.check = None;
            }
            let installed = row
                .job
                .as_ref()
                .and_then(|job| job.result.lock().unwrap().take());
            if let Some(res) = installed {
                match res {
                    Ok(inst) => {
                        row.message = Some(format!("{} wurde eingerichtet.", inst.name));
                        finished = Some(inst);
                    }
                    Err(e) => row.message = Some(e),
                }
                row.job = None;
            }
        }
        if self
            .rows
            .iter()
            .any(|r| r.check.is_some() || r.job.is_some())
        {
            ctx.request_repaint_after(Duration::from_millis(150));
        }

        let mut open = self.open;
        egui::Window::new("Engine-Updates")
            .open(&mut open)
            .default_width(560.0)
            .show(ctx, |ui| {
                for i in 0..self.rows.len() {
                    if i > 0 {
                        ui.separator();
                    }
                    row_ui(ui, &mut self.rows[i], settings);
                }
                ui.separator();
                if let Some(root) = default_install_root() {
                    ui.label(
                        RichText::new(format!(
                            "Neue Versionen werden nach {} entpackt. Bisherige Installationen bleiben erhalten.",
                            root.display()
                        ))
                        .small()
                        .weak(),
                    );
                }
                if ui.button("Erneut prüfen").clicked() {
                    for row in &mut self.rows {
                        if row.job.is_none() {
                            row.release = None;
                            start_check(row, ui.ctx());
                        }
                    }
                }
            });
        self.open = open;
        finished
    }
}

fn start_check(row: &mut Row, ctx: &egui::Context) {
    let slot: CheckSlot = Arc::default();
    row.check = Some(slot.clone());
    row.message = None;
    let family = row.family;
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let res = latest_release(family).map_err(|e| e.to_string());
        *slot.lock().unwrap() = Some(res);
        ctx.request_repaint();
    });
}

/// Bei Lc0 dieselbe Variante (Backend) wie bisher vorschlagen, falls erkennbar.
fn preferred_asset(family: EngineFamily, assets: &[Asset], settings: &Settings) -> usize {
    let installed = settings.engines.iter().find(|c| family.matches(&c.name));
    if let Some(cfg) = installed {
        let path = cfg.path.to_string_lossy().to_lowercase();
        // Längste passende Variante gewinnt ("cuda12-nodll" vor "cuda12")
        let mut best: Option<(usize, usize)> = None;
        for (i, a) in assets.iter().enumerate() {
            let v = a.variant().to_lowercase();
            if path.contains(&v) && best.is_none_or(|(_, len)| v.len() > len) {
                best = Some((i, v.len()));
            }
        }
        if let Some((i, _)) = best {
            return i;
        }
    }
    0
}

fn row_ui(ui: &mut Ui, row: &mut Row, settings: &Settings) {
    let family = row.family;
    ui.heading(family.display_name());
    let installed = settings.engines.iter().find(|c| family.matches(&c.name));
    ui.label(match installed {
        Some(c) => format!("Eingerichtet: {}", c.name),
        None => "Noch nicht eingerichtet.".into(),
    });

    let release = match &row.release {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Suche neueste Version …");
            });
            return;
        }
        Some(Err(e)) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Abfrage fehlgeschlagen: {e}"),
            );
            return;
        }
        Some(Ok(r)) => r.clone(),
    };
    ui.horizontal(|ui| {
        let title = release
            .name
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| release.tag_name.clone());
        ui.label(format!("Neueste Version: {title} vom {}", release.date()));
        if !release.html_url.is_empty() {
            ui.hyperlink_to("Neuerungen", &release.html_url);
        }
    });
    let newer = installed.map(|c| is_newer(&release.tag_name, &c.name));
    let status = match newer {
        None => RichText::new("Kann direkt installiert werden."),
        Some(Some(true)) => RichText::new("⬆ Update verfügbar").strong(),
        Some(Some(false)) => RichText::new("✔ Du hast die neueste Version."),
        Some(None) => {
            RichText::new("Installierte Version nicht vergleichbar (z. B. Entwicklerversion).")
        }
    };
    ui.label(status);

    if !cfg!(windows) {
        ui.label(
            RichText::new("Automatisches Einrichten gibt es vorerst nur unter Windows.").weak(),
        );
        return;
    }
    if row.assets.is_empty() {
        ui.label("Im Release gibt es keine passende Windows-Datei.");
        return;
    }

    if let Some(job) = row.job.clone() {
        let (done, total) = *job.progress.lock().unwrap();
        let frac = if total > 0 {
            done as f32 / total as f32
        } else {
            0.0
        };
        ui.horizontal(|ui| {
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_width(320.0)
                    .text(format!("{:.0} / {:.0} MB", mb(done), mb(total))),
            );
            if ui.button("Abbrechen").clicked() {
                job.cancel.store(true, Ordering::Relaxed);
            }
        });
        if frac >= 1.0 {
            ui.label(RichText::new("Entpacken und Prüfen …").weak());
        }
        return;
    }

    ui.horizontal(|ui| {
        if row.assets.len() > 1 {
            ui.label("Variante:");
            egui::ComboBox::from_id_salt(("asset", family.repo()))
                .selected_text(row.assets[row.selected].variant())
                .show_ui(ui, |ui| {
                    for (i, a) in row.assets.iter().enumerate() {
                        let label = format!("{}  ({:.0} MB)", a.variant(), mb(a.size));
                        ui.selectable_value(&mut row.selected, i, label);
                    }
                });
        }
        let asset = row.assets[row.selected].clone();
        let verb = if installed.is_some() {
            "Aktualisieren"
        } else {
            "Herunterladen und einrichten"
        };
        if ui
            .button(format!("{verb} ({:.0} MB)", mb(asset.size)))
            .clicked()
        {
            row.message = None;
            row.job = Some(start_install(family, asset, ui.ctx()));
        }
    });
    if family == EngineFamily::Lc0 {
        ui.label(
            RichText::new(
                "Tipp: onnx-dml läuft auf jeder DirectX-12-Grafikkarte; für NVIDIA-Karten ist cuda12 meist schneller. \
                 Die Netz-Datei der bisherigen Lc0-Installation wird übernommen.",
            )
            .small()
            .weak(),
        );
    }
    if let Some(m) = &row.message {
        ui.label(m);
    }
}

fn start_install(family: EngineFamily, asset: Asset, ctx: &egui::Context) -> Arc<Job> {
    let job: Arc<Job> = Arc::default();
    let j = job.clone();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let res = (|| {
            let root = default_install_root()
                .ok_or_else(|| "Kein Ordner für Engines gefunden".to_string())?;
            let progress = |done: u64, total: u64| {
                *j.progress.lock().unwrap() = (done, total);
            };
            let exe = download_and_install(family, &asset, &root, &progress, &j.cancel)
                .map_err(|e| e.to_string())?;
            // Probestart: läuft das Programm und spricht es UCI?
            let engine = Engine::start(&exe, || {}).map_err(|e| e.to_string())?;
            let weights = exe.parent().and_then(find_weights);
            Ok::<_, String>(Installed {
                family,
                exe,
                name: engine.name.clone(),
                options: engine.options.clone(),
                weights,
            })
        })();
        *j.result.lock().unwrap() = Some(res);
        ctx.request_repaint();
    });
    job
}

/// Neu installierte Version in die Einstellungen übernehmen: vorhandenen
/// Eintrag derselben Engine umstellen (Optionen bleiben) oder neu anlegen.
/// Gibt einen Hinweis für die Statuszeile zurück (evtl. leer).
pub fn apply_to_settings(settings: &mut Settings, inst: &Installed) -> String {
    let known = |name: &str| {
        inst.options
            .iter()
            .any(|o| o.name.eq_ignore_ascii_case(name))
    };
    let mut note = String::new();
    match settings
        .engines
        .iter()
        .position(|c| inst.family.matches(&c.name))
    {
        Some(i) => {
            let cfg = &mut settings.engines[i];
            let old_dir = cfg.path.parent().map(|p| p.to_path_buf());
            cfg.path = inst.exe.clone();
            cfg.name = inst.name.clone();
            // Optionen behalten, die es in der neuen Version noch gibt
            cfg.options.retain(|k, _| known(k));
            if inst.family == schach_update::EngineFamily::Lc0
                && inst.weights.is_none()
                && !cfg.options.contains_key("WeightsFile")
            {
                match old_dir.as_deref().and_then(schach_update::find_weights) {
                        Some(w) => {
                            cfg.options.insert("WeightsFile".into(), w.display().to_string());
                            note = format!(" Netz-Datei übernommen: {}.", w.display());
                        }
                        None => {
                            note = " Achtung: keine Netz-Datei gefunden, bitte unter „Engines …“ die Option WeightsFile setzen.".into()
                        }
                    }
            }
        }
        None => {
            let options = crate::engines::default_options(&inst.name, &inst.options);
            settings.add_engine(EngineConfig {
                name: inst.name.clone(),
                path: inst.exe.clone(),
                options,
            });
            if inst.family == schach_update::EngineFamily::Lc0 && inst.weights.is_none() {
                note = " Lc0 braucht noch eine Netz-Datei (Option WeightsFile unter „Engines …“)."
                    .into();
            }
        }
    }
    note
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use schach_engine::OptionKind;

    fn spin(name: &str) -> EngineOption {
        EngineOption {
            name: name.into(),
            kind: OptionKind::Spin {
                default: 1,
                min: 1,
                max: 1024,
            },
        }
    }

    #[test]
    fn update_behaelt_optionen_und_netz() {
        let dir = std::env::temp_dir().join("chessman-test-lc0-alt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("netz.pb.gz"), b"x").unwrap();
        let mut s = Settings::default();
        s.engines.push(EngineConfig {
            name: "Stockfish 17".into(),
            path: "/alt/stockfish.exe".into(),
            options: [("Threads".into(), "7".into()), ("Weg".into(), "1".into())].into(),
        });
        s.engines.push(EngineConfig {
            name: "Lc0 v0.31.2".into(),
            path: dir.join("lc0.exe"),
            options: Default::default(),
        });

        let note = apply_to_settings(
            &mut s,
            &Installed {
                family: EngineFamily::Stockfish,
                exe: "/neu/stockfish.exe".into(),
                name: "Stockfish 19".into(),
                options: vec![spin("Threads"), spin("Hash")],
                weights: None,
            },
        );
        assert!(note.is_empty());
        assert_eq!(s.engines[0].name, "Stockfish 19");
        assert_eq!(s.engines[0].path, PathBuf::from("/neu/stockfish.exe"));
        assert_eq!(
            s.engines[0].options.len(),
            1,
            "veraltete Option entfernt, Threads behalten"
        );

        let note = apply_to_settings(
            &mut s,
            &Installed {
                family: EngineFamily::Lc0,
                exe: "/neu/lc0/lc0.exe".into(),
                name: "Lc0 v0.32.1".into(),
                options: vec![EngineOption {
                    name: "WeightsFile".into(),
                    kind: OptionKind::String {
                        default: "<autodiscover>".into(),
                    },
                }],
                weights: None,
            },
        );
        assert!(note.contains("Netz-Datei übernommen"), "{note}");
        assert_eq!(
            s.engines[1].options["WeightsFile"],
            dir.join("netz.pb.gz").display().to_string()
        );
        assert_eq!(s.engines.len(), 2);
    }
}
