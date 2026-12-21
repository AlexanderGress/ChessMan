//! Fenster „Engines verwalten“: Engines hinzufügen/entfernen, UCI-Optionen.

use std::collections::HashMap;
use std::path::PathBuf;

use eframe::egui::{self, RichText, Ui};
use schach_engine::{Engine, EngineOption, OptionKind};

use crate::settings::{EngineConfig, Settings, Slot};

/// Ergebnis einer Bedienung im Fenster.
#[derive(PartialEq)]
pub enum ManagerChange {
    None,
    /// Liste oder aktive Engine geändert.
    List,
    /// Optionen der Engine mit diesem Index geändert.
    Options(usize),
}

#[derive(Default)]
pub struct EngineManager {
    pub open: bool,
    selected: usize,
    /// Optionsliste je Engine-Pfad (beim ersten Öffnen von der Engine erfragt).
    options: HashMap<PathBuf, Vec<EngineOption>>,
    filter: String,
    error: Option<String>,
    /// Eingabepuffer für Textoptionen (übernommen beim Verlassen des Feldes).
    text_buffers: HashMap<String, String>,
}

impl EngineManager {
    /// Optionen einer Engine bekannt machen (z. B. von der laufenden Analyse).
    pub fn remember_options(&mut self, path: &std::path::Path, opts: Vec<EngineOption>) {
        self.options.entry(path.to_path_buf()).or_insert(opts);
    }

    pub fn show(&mut self, ctx: &egui::Context, settings: &mut Settings) -> ManagerChange {
        let mut change = ManagerChange::None;
        let mut open = self.open;
        egui::Window::new("Engines verwalten")
            .open(&mut open)
            .default_size([620.0, 520.0])
            .show(ctx, |ui| change = self.contents(ui, settings));
        self.open = open;
        change
    }

    fn contents(&mut self, ui: &mut Ui, settings: &mut Settings) -> ManagerChange {
        let mut change = ManagerChange::None;
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.horizontal(|ui| {
            if ui.button("Engine hinzufügen …").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_title("Engine auswählen (z. B. stockfish.exe oder lc0.exe)")
                    .add_filter("Programme", &["exe", ""])
                    .pick_file()
            {
                match self.add_engine(path, settings) {
                    Ok(()) => change = ManagerChange::List,
                    Err(e) => self.error = Some(e),
                }
            }
            ui.label(
                RichText::new(
                    "CPU-Engines wie Stockfish und GPU-Engines wie Lc0 werden gleich eingebunden.",
                )
                .weak(),
            );
        });
        ui.separator();

        if settings.engines.is_empty() {
            ui.label("Noch keine Engine eingerichtet.");
            return change;
        }
        let mut remove = None;
        ui.label(RichText::new("CPU / GPU: welche Engine auf welchem Analyseplatz läuft (nochmal klicken = Platz leeren).").small().weak());
        egui::Grid::new("engine-list")
            .striped(true)
            .num_columns(5)
            .show(ui, |ui| {
                ui.label(RichText::new("CPU").small());
                ui.label(RichText::new("GPU").small());
                ui.end_row();
                for i in 0..settings.engines.len() {
                    for slot in Slot::ALL {
                        let on = settings.slot(slot) == Some(i);
                        if ui
                            .radio(on, "")
                            .on_hover_text(format!("Als {} verwenden", slot.label()))
                            .clicked()
                        {
                            settings.set_slot(slot, if on { None } else { Some(i) });
                            change = ManagerChange::List;
                        }
                    }
                    let e = &settings.engines[i];
                    if ui.selectable_label(self.selected == i, &e.name).clicked() {
                        self.selected = i;
                    }
                    ui.label(RichText::new(e.path.display().to_string()).small().weak());
                    if ui.small_button("Entfernen").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            settings.remove_engine(i);
            self.selected = self.selected.min(settings.engines.len().saturating_sub(1));
            return ManagerChange::List;
        }

        let Some(cfg) = settings.engines.get_mut(self.selected) else {
            return change;
        };
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading(format!("Optionen: {}", cfg.name));
        });
        if !self.options.contains_key(&cfg.path) {
            match Engine::start(&cfg.path, || {}) {
                Ok(e) => {
                    self.options.insert(cfg.path.clone(), e.options.clone());
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                    return change;
                }
            }
        }
        let opts = self.options[&cfg.path].clone();
        ui.horizontal(|ui| {
            ui.label("Suchen:");
            ui.text_edit_singleline(&mut self.filter);
            if ui.button("Alles auf Standard").clicked() {
                cfg.options.clear();
                change = ManagerChange::Options(self.selected);
            }
        });
        let filter = self.filter.to_lowercase();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("engine-options")
                    .striped(true)
                    .num_columns(2)
                    .show(ui, |ui| {
                        for opt in opts
                            .iter()
                            .filter(|o| o.name.to_lowercase().contains(&filter))
                        {
                            if matches!(opt.kind, OptionKind::Button) {
                                continue;
                            }
                            let changed_label = cfg.options.contains_key(&opt.name);
                            let mut label = RichText::new(&opt.name);
                            if changed_label {
                                label = label.strong();
                            }
                            ui.label(label);
                            if option_widget(ui, opt, &mut cfg.options, &mut self.text_buffers) {
                                change = ManagerChange::Options(self.selected);
                            }
                            ui.end_row();
                        }
                    });
            });
        change
    }

    fn add_engine(&mut self, path: PathBuf, settings: &mut Settings) -> Result<(), String> {
        let engine = Engine::start(&path, || {}).map_err(|e| e.to_string())?;
        let cfg = EngineConfig {
            name: engine.name.clone(),
            path: path.clone(),
            options: default_options(&engine.name, &engine.options),
        };
        self.options.insert(path, engine.options.clone());
        self.selected = settings.add_engine(cfg);
        self.error = None;
        Ok(())
    }
}

/// Vernünftige Startwerte: bei CPU-Engines alle Kerne bis auf einen und
/// 256 MB Hash; Gewinn/Remis/Verlust-Anzeige, wenn die Engine sie kann.
pub fn default_options(
    name: &str,
    opts: &[EngineOption],
) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    let find = |n: &str| opts.iter().find(|o| o.name.eq_ignore_ascii_case(n));
    let lower = name.to_lowercase();
    let is_lc0 = lower.contains("lc0") || lower.contains("leela");
    if !is_lc0 {
        if let Some(EngineOption {
            name,
            kind: OptionKind::Spin { max, .. },
        }) = find("Threads")
        {
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            let threads = (cores.saturating_sub(1).max(1) as i64).min(*max);
            out.insert(name.clone(), threads.to_string());
        }
        if let Some(EngineOption {
            name,
            kind: OptionKind::Spin { max, .. },
        }) = find("Hash")
        {
            out.insert(name.clone(), 256.min(*max).to_string());
        }
    }
    if let Some(o) = find("UCI_ShowWDL") {
        out.insert(o.name.clone(), "true".into());
    }
    out
}

/// Eingabefeld für eine Option. Gespeichert wird nur, was vom Standard abweicht.
fn option_widget(
    ui: &mut Ui,
    opt: &EngineOption,
    values: &mut std::collections::BTreeMap<String, String>,
    buffers: &mut HashMap<String, String>,
) -> bool {
    let default = opt.default_value();
    let current = values
        .get(&opt.name)
        .cloned()
        .unwrap_or_else(|| default.clone());
    let mut new = current.clone();
    ui.horizontal(|ui| {
        match &opt.kind {
            OptionKind::Check { .. } => {
                let mut b = current == "true";
                if ui.checkbox(&mut b, "").changed() {
                    new = b.to_string();
                }
            }
            OptionKind::Spin { min, max, .. } => {
                let mut v: i64 = current.parse().unwrap_or(0);
                if ui
                    .add(egui::DragValue::new(&mut v).range(*min..=*max))
                    .changed()
                {
                    new = v.to_string();
                }
            }
            OptionKind::Combo { choices, .. } => {
                egui::ComboBox::from_id_salt(&opt.name)
                    .selected_text(&current)
                    .show_ui(ui, |ui| {
                        for c in choices {
                            ui.selectable_value(&mut new, c.clone(), c);
                        }
                    });
            }
            OptionKind::String { .. } => {
                let buf = buffers
                    .entry(opt.name.clone())
                    .or_insert_with(|| current.clone());
                let resp = ui.add(egui::TextEdit::singleline(buf).desired_width(280.0));
                if resp.lost_focus() {
                    new = buf.clone();
                } else if !resp.has_focus() {
                    buf.clone_from(&current);
                }
            }
            OptionKind::Button => {}
        }
        if current != default
            && ui
                .small_button("↺")
                .on_hover_text(format!("Standard: {default}"))
                .clicked()
        {
            new = default.clone();
        }
    });
    if new == current {
        return false;
    }
    if new == default {
        values.remove(&opt.name);
    } else {
        values.insert(opt.name.clone(), new);
    }
    true
}
