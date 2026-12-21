//! Partieliste einer Datenbank als Tabelle.

use eframe::egui::{self, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use schach_game::Game;

use crate::library::Database;

/// Zustand eines Partielisten-Reiters.
#[derive(Default)]
pub struct GameList {
    pub selected: Option<usize>,
    pub filter: String,
}

pub enum GameListAction {
    /// Partie im Brett-Reiter öffnen (Doppelklick oder Enter).
    Open(usize),
    /// Neue Partie in dieser Datenbank anlegen.
    NewGame,
}

/// Kopfzeilenwert, „?“ und leere Werte als leer.
fn field<'a>(g: &'a Game, key: &str) -> &'a str {
    match g.header(key) {
        Some(v) if !v.is_empty() && v != "?" && !v.starts_with("????") => v,
        _ => "",
    }
}

fn matches(g: &Game, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    [
        "White",
        "Black",
        "Event",
        "Site",
        "Date",
        "ECO",
        "Annotator",
    ]
    .iter()
    .any(|k| field(g, k).to_lowercase().contains(filter))
}

impl GameList {
    pub fn show(&mut self, ui: &mut Ui, db: &Database) -> Option<GameListAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.heading(&db.name);
            let mut info = format!("{} Partien · {}", db.games.len(), db.kind.label());
            if db.dirty {
                info.push_str(" · ungespeichert");
            }
            ui.label(RichText::new(info).weak());
            ui.add_space(16.0);
            ui.label("Suche:");
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Spieler, Turnier, ECO …")
                    .desired_width(200.0),
            );
            if !self.filter.is_empty() && ui.small_button("✕").clicked() {
                self.filter.clear();
            }
            ui.add_space(16.0);
            if ui.button("＋ Neue Partie").clicked() {
                action = Some(GameListAction::NewGame);
            }
        });
        if let Some(p) = &db.path {
            ui.label(RichText::new(p.display().to_string()).weak().small());
        }
        ui.separator();

        let filter = self.filter.trim().to_lowercase();
        let rows: Vec<usize> = (0..db.games.len())
            .filter(|&i| matches(&db.games[i], &filter))
            .collect();

        // Enter öffnet die ausgewählte Partie, ↑/↓ wechseln die Auswahl
        if !ui.ctx().egui_wants_keyboard_input() {
            let none = egui::Modifiers::NONE;
            let (enter, up, down) = ui.input_mut(|i| {
                (
                    i.consume_key(none, egui::Key::Enter),
                    i.consume_key(none, egui::Key::ArrowUp),
                    i.consume_key(none, egui::Key::ArrowDown),
                )
            });
            let pos = self
                .selected
                .and_then(|s| rows.iter().position(|&r| r == s));
            if down {
                self.selected = rows
                    .get(pos.map_or(0, |p| p + 1))
                    .copied()
                    .or(self.selected);
            }
            if up {
                self.selected = pos
                    .and_then(|p| p.checked_sub(1))
                    .and_then(|p| rows.get(p).copied())
                    .or(self.selected);
            }
            if enter && let Some(s) = self.selected {
                action = Some(GameListAction::Open(s));
            }
        }

        if rows.is_empty() {
            ui.label(
                RichText::new(if db.games.is_empty() {
                    "Diese Datenbank enthält noch keine Partien."
                } else {
                    "Keine Partie passt zur Suche."
                })
                .weak(),
            );
            return action;
        }

        let text_height = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        let mut open = None;
        // Texte nicht markierbar, sonst schlucken sie Klicks auf die Zeile
        ui.style_mut().interaction.selectable_labels = false;
        TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(Sense::click())
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::auto().at_least(36.0))
            .column(Column::initial(170.0).at_least(60.0).clip(true))
            .column(Column::initial(170.0).at_least(60.0).clip(true))
            .column(Column::auto().at_least(50.0))
            .column(Column::auto().at_least(80.0))
            .column(Column::auto().at_least(40.0))
            .column(Column::auto().at_least(40.0))
            .column(Column::remainder().at_least(80.0).clip(true))
            .header(text_height, |mut header| {
                for title in [
                    "Nr.", "Weiß", "Schwarz", "Erg.", "Datum", "ECO", "Züge", "Turnier",
                ] {
                    header.col(|ui| {
                        ui.strong(title);
                    });
                }
            })
            .body(|body| {
                body.rows(text_height, rows.len(), |mut row| {
                    let i = rows[row.index()];
                    let g = &db.games[i];
                    row.set_selected(self.selected == Some(i));
                    row.col(|ui| {
                        ui.label((i + 1).to_string());
                    });
                    row.col(|ui| {
                        ui.label(field(g, "White"));
                    });
                    row.col(|ui| {
                        ui.label(field(g, "Black"));
                    });
                    row.col(|ui| {
                        ui.label(g.header("Result").unwrap_or("*"));
                    });
                    row.col(|ui| {
                        ui.label(field(g, "Date"));
                    });
                    row.col(|ui| {
                        ui.label(field(g, "ECO"));
                    });
                    row.col(|ui| {
                        ui.label(g.mainline().len().div_ceil(2).to_string());
                    });
                    row.col(|ui| {
                        let event = field(g, "Event");
                        let site = field(g, "Site");
                        ui.label(match (event.is_empty(), site.is_empty()) {
                            (false, false) => format!("{event}, {site}"),
                            (false, true) => event.to_string(),
                            (true, false) => site.to_string(),
                            (true, true) => String::new(),
                        });
                    });
                    let resp = row.response();
                    if resp.clicked() {
                        self.selected = Some(i);
                    }
                    if resp.double_clicked() {
                        open = Some(i);
                    }
                });
            });
        if let Some(i) = open {
            self.selected = Some(i);
            action = Some(GameListAction::Open(i));
        }
        action
    }
}
