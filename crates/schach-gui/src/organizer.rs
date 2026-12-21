//! Organizer: alle gemerkten Datenbanken als Icons.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui,
    Vec2,
};

use crate::library::{DbKind, display_name};
use crate::settings::DbEntry;

/// Was der Benutzer im Organizer ausgelöst hat.
pub enum OrganizerAction {
    /// Datenbank öffnen (Doppelklick).
    Open(PathBuf),
    /// Aus dem Organizer entfernen (die Datei bleibt unverändert).
    Remove(usize),
    /// Vorhandene Datei hinzufügen.
    Add,
    /// Alle Datenbanken eines Ordners hinzufügen.
    AddFolder,
    /// Neue, leere PGN-Datenbank anlegen.
    Create,
}

/// Zusatzinfos zu einer gerade geöffneten Datenbank.
pub struct LoadedInfo {
    pub path: PathBuf,
    pub games: usize,
    pub dirty: bool,
}

#[derive(Default)]
pub struct Organizer {
    selected: Option<usize>,
}

const CELL: Vec2 = Vec2::new(132.0, 128.0);

impl Organizer {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        entries: &[DbEntry],
        loaded: &[LoadedInfo],
    ) -> Option<OrganizerAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            ui.heading("Datenbanken");
            ui.add_space(16.0);
            if ui
                .button("＋ Datenbank hinzufügen …")
                .on_hover_text("PGN- oder ChessBase-Dateien (.pgn, .cbh, .cbv) aufnehmen, auch mehrere auf einmal")
                .clicked()
            {
                action = Some(OrganizerAction::Add);
            }
            if ui
                .button("＋ Ordner durchsuchen …")
                .on_hover_text("Alle Datenbanken in einem Ordner (mit Unterordnern) aufnehmen")
                .clicked()
            {
                action = Some(OrganizerAction::AddFolder);
            }
            if ui
                .button("Neue Datenbank …")
                .on_hover_text("Leere PGN-Datei anlegen")
                .clicked()
            {
                action = Some(OrganizerAction::Create);
            }
        });
        ui.label(
            RichText::new("Doppelklick öffnet die Partieliste. Rechtsklick für weitere Aktionen.")
                .weak(),
        );
        ui.separator();

        if entries.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Noch keine Datenbanken.").size(18.0));
                ui.label("Füge mit „Datenbank hinzufügen …“ eine PGN- oder ChessBase-Datei hinzu");
                ui.label(
                    "oder nimm mit „Ordner durchsuchen …“ alle Datenbanken eines Ordners auf.",
                );
            });
            return action;
        }

        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                    for (i, entry) in entries.iter().enumerate() {
                        let info = loaded.iter().find(|l| l.path == entry.path);
                        let resp = self.icon(ui, i, entry, info);
                        if resp.clicked() {
                            self.selected = Some(i);
                        }
                        if resp.double_clicked() {
                            action = Some(OrganizerAction::Open(entry.path.clone()));
                        }
                        resp.context_menu(|ui| {
                            self.selected = Some(i);
                            if ui.button("Öffnen").clicked() {
                                action = Some(OrganizerAction::Open(entry.path.clone()));
                                ui.close();
                            }
                            if ui.button("Aus dem Organizer entfernen").clicked() {
                                action = Some(OrganizerAction::Remove(i));
                                ui.close();
                            }
                            ui.separator();
                            ui.label(RichText::new(entry.path.display().to_string()).weak());
                        });
                    }
                });
            });
        if let Some(OrganizerAction::Remove(i)) = &action
            && self.selected == Some(*i)
        {
            self.selected = None;
        }
        action
    }

    fn icon(
        &self,
        ui: &mut Ui,
        index: usize,
        entry: &DbEntry,
        info: Option<&LoadedInfo>,
    ) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(CELL, Sense::click());
        let resp = resp.on_hover_text(entry.path.display().to_string());
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let exists = entry.path.exists();
        let selected = self.selected == Some(index);
        if selected || resp.hovered() {
            let fill = if selected {
                visuals.selection.bg_fill.gamma_multiply(0.6)
            } else {
                visuals.widgets.hovered.weak_bg_fill
            };
            painter.rect_filled(rect, CornerRadius::same(8), fill);
        }

        let kind = DbKind::of(&entry.path);
        let base = match kind {
            DbKind::ChessBase => Color32::from_rgb(0xc6, 0x28, 0x28),
            _ => Color32::from_rgb(0x2e, 0x7d, 0x32),
        };
        let base = if exists {
            base
        } else {
            Color32::from_gray(110)
        };
        draw_cylinder(
            &painter,
            Pos2::new(rect.center().x, rect.top() + 12.0),
            base,
        );
        // Kürzel auf dem Zylinder
        painter.text(
            Pos2::new(rect.center().x, rect.top() + 46.0),
            Align2::CENTER_CENTER,
            match kind {
                DbKind::ChessBase => "CB",
                _ => "PGN",
            },
            FontId::proportional(14.0),
            Color32::WHITE,
        );

        // Name (bis zu zwei Zeilen) und Partienzahl
        let mut name = display_name(&entry.path);
        if info.is_some_and(|i| i.dirty) {
            name.push_str(" ●");
        }
        let galley = painter.layout(
            name,
            FontId::proportional(14.0),
            visuals.strong_text_color(),
            CELL.x - 8.0,
        );
        let name_pos = Pos2::new(rect.center().x - galley.size().x / 2.0, rect.top() + 80.0);
        let name_height = galley.size().y.min(36.0);
        painter
            .with_clip_rect(Rect::from_min_size(
                Pos2::new(rect.left(), name_pos.y),
                Vec2::new(CELL.x, 36.0),
            ))
            .galley(name_pos, galley, visuals.strong_text_color());
        let count = info.map(|i| i.games).or(entry.games);
        let detail = if !exists {
            "Datei fehlt".to_string()
        } else {
            match count {
                Some(1) => "1 Partie".to_string(),
                Some(n) => format!("{n} Partien"),
                None => kind.label().to_string(),
            }
        };
        painter.text(
            Pos2::new(rect.center().x, name_pos.y + name_height + 2.0),
            Align2::CENTER_TOP,
            detail,
            FontId::proportional(11.5),
            visuals.weak_text_color(),
        );
        resp
    }
}

/// Datenbank-Symbol: Zylinder (drei Scheiben) in `color`, oben mittig bei `top`.
fn draw_cylinder(painter: &egui::Painter, top: Pos2, color: Color32) {
    let rx = 26.0;
    let ry = 8.0;
    let height = 52.0;
    let dark = color.gamma_multiply(0.7);
    let outline = Stroke::new(1.5, color.gamma_multiply(0.45));
    let top_c = Pos2::new(top.x, top.y + ry);
    let bottom_c = Pos2::new(top.x, top.y + ry + height);
    // Körper
    painter.add(Shape::ellipse_filled(bottom_c, Vec2::new(rx, ry), dark));
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(top.x - rx, top_c.y),
            Pos2::new(top.x + rx, bottom_c.y),
        ),
        CornerRadius::ZERO,
        color,
    );
    painter.add(Shape::ellipse_stroke(bottom_c, Vec2::new(rx, ry), outline));
    painter.line_segment(
        [
            Pos2::new(top.x - rx, top_c.y),
            Pos2::new(top.x - rx, bottom_c.y),
        ],
        outline,
    );
    painter.line_segment(
        [
            Pos2::new(top.x + rx, top_c.y),
            Pos2::new(top.x + rx, bottom_c.y),
        ],
        outline,
    );
    // Trennlinien zwischen den „Scheiben“
    for k in 1..3 {
        let y = top_c.y + height * k as f32 / 3.0;
        let points: Vec<Pos2> = (0..=16)
            .map(|j| {
                let t = std::f32::consts::PI * j as f32 / 16.0;
                Pos2::new(top.x - rx * t.cos(), y + ry * t.sin())
            })
            .collect();
        painter.add(Shape::line(points, outline));
    }
    // Deckel
    painter.add(Shape::ellipse_filled(
        top_c,
        Vec2::new(rx, ry),
        color.gamma_multiply(1.25),
    ));
    painter.add(Shape::ellipse_stroke(top_c, Vec2::new(rx, ry), outline));
}
