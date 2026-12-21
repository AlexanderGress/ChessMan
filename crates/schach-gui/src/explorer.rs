//! Eröffnungsfenster am Brett: Lichess-Explorer (Meister, Lichess-Partien)
//! oder Statistik der eigenen Datenbank.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Ui, Vec2};
use schach_core::{Chess, Move};
use schach_explorer::lichess::{self, ExplorerError, Source};
use schach_explorer::{Explorer, LocalIndex, Stats, position_key};

use crate::library::Database;
use crate::settings::{ExplorerSource, Settings};

/// Was der Benutzer im Eröffnungsfenster ausgelöst hat.
pub enum ExplorerAction {
    /// Zug auf dem Brett ausführen.
    Play(Move),
    /// Einstellungen (Quelle, Filter, Token) geändert: speichern.
    SettingsChanged,
}

type Key = (Source, String);
type Answer = (Key, Result<Explorer, ExplorerError>);

pub struct ExplorerPanel {
    cache: HashMap<Key, Result<Explorer, ExplorerError>>,
    /// Laufende Anfrage (Lichess erlaubt nur eine gleichzeitig).
    pending: Option<Key>,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
    /// Nach HTTP 429 bis hierhin keine Anfragen.
    blocked_until: Option<Instant>,
    /// Token, den Lichess abgelehnt hat (nicht erneut versuchen).
    rejected_token: Option<String>,
    token_input: String,
    /// Index der eigenen Datenbank: (Datenbank-Kennung, Version, Index).
    local: Option<(usize, u64, LocalIndex)>,
}

impl Default for ExplorerPanel {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            cache: HashMap::new(),
            pending: None,
            tx,
            rx,
            blocked_until: None,
            rejected_token: None,
            token_input: String::new(),
            local: None,
        }
    }
}

const SPEEDS: [(&str, &str); 5] = [
    ("bullet", "Bullet"),
    ("blitz", "Blitz"),
    ("rapid", "Schnellschach"),
    ("classical", "Klassisch"),
    ("correspondence", "Fernschach"),
];
/// Elo-Gruppen des Lichess-Explorers (Untergrenzen).
const RATINGS: [u32; 8] = [1000, 1200, 1400, 1600, 1800, 2000, 2200, 2500];

fn lichess_source(settings: &Settings) -> Option<Source> {
    match settings.explorer_source {
        ExplorerSource::Masters => Some(Source::Masters),
        ExplorerSource::Lichess => Some(Source::Lichess {
            speeds: settings.explorer_speeds.clone(),
            ratings: settings.explorer_ratings.clone(),
        }),
        ExplorerSource::Database => None,
    }
}

impl ExplorerPanel {
    /// Antworten abholen (jeden Frame).
    fn poll(&mut self) {
        while let Ok((key, result)) = self.rx.try_recv() {
            if self.pending.as_ref() == Some(&key) {
                self.pending = None;
            }
            match result {
                Err(ExplorerError::RateLimited) => {
                    self.blocked_until = Some(Instant::now() + Duration::from_secs(60));
                }
                Err(ExplorerError::Unauthorized) => {
                    self.rejected_token = Some(String::new()); // wird unten gesetzt
                    self.cache.insert(key, Err(ExplorerError::Unauthorized));
                }
                other => {
                    self.cache.insert(key, other);
                }
            }
        }
    }

    fn request(&mut self, ctx: &egui::Context, key: Key, pos: Chess, token: String) {
        self.pending = Some(key.clone());
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = lichess::fetch(&key.0, &pos, &token);
            let _ = tx.send((key, result));
            ctx.request_repaint();
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        pos: &Chess,
        db: Option<&Database>,
        settings: &mut Settings,
    ) -> Option<ExplorerAction> {
        self.poll();
        if self.rejected_token.as_deref() == Some("") {
            self.rejected_token = Some(settings.lichess_token.clone());
        }
        let mut action = None;

        // Quelle
        ui.horizontal(|ui| {
            ui.strong("Eröffnungen");
            let db_label = db.map_or("Diese Datenbank".to_string(), |d| {
                format!("Datenbank „{}“", d.name)
            });
            let label = |s: ExplorerSource| match s {
                ExplorerSource::Masters => "Lichess: Meisterpartien".to_string(),
                ExplorerSource::Lichess => "Lichess: Online-Partien".to_string(),
                ExplorerSource::Database => db_label.clone(),
            };
            let mut src = settings.explorer_source;
            egui::ComboBox::from_id_salt("explorer-source")
                .selected_text(label(src))
                .width(210.0)
                .show_ui(ui, |ui| {
                    for s in [
                        ExplorerSource::Masters,
                        ExplorerSource::Lichess,
                        ExplorerSource::Database,
                    ] {
                        ui.selectable_value(&mut src, s, label(s));
                    }
                });
            if src != settings.explorer_source {
                settings.explorer_source = src;
                action = Some(ExplorerAction::SettingsChanged);
            }
        });

        if settings.explorer_source == ExplorerSource::Lichess && self.lichess_filter(ui, settings)
        {
            action = Some(ExplorerAction::SettingsChanged);
        }
        ui.separator();

        let result: Result<Explorer, String> = match lichess_source(settings) {
            None => match db {
                Some(d) => Ok(self.local_query(d, pos)),
                None => Err("Keine Datenbank geöffnet.".into()),
            },
            Some(source) => {
                if settings.lichess_token.trim().is_empty() {
                    if self.token_form(ui, settings, None) {
                        action = Some(ExplorerAction::SettingsChanged);
                    }
                    return action;
                }
                if self.rejected_token.as_deref() == Some(settings.lichess_token.as_str()) {
                    if self.token_form(ui, settings, Some("Lichess hat den Token abgelehnt.")) {
                        action = Some(ExplorerAction::SettingsChanged);
                    }
                    return action;
                }
                let key = (source, position_key(pos));
                match self.cache.get(&key) {
                    Some(Ok(ex)) => Ok(ex.clone()),
                    Some(Err(e)) => {
                        let msg = e.to_string();
                        ui.colored_label(ui.visuals().error_fg_color, msg);
                        if ui.button("Erneut versuchen").clicked() {
                            self.cache.remove(&key);
                        }
                        return action;
                    }
                    None => {
                        let blocked = self
                            .blocked_until
                            .filter(|t| *t > Instant::now())
                            .map(|t| t - Instant::now());
                        if let Some(wait) = blocked {
                            ui.label(format!(
                                "Lichess bittet um eine Pause – nächste Abfrage in {} s.",
                                wait.as_secs() + 1
                            ));
                            ui.ctx().request_repaint_after(Duration::from_secs(1));
                        } else {
                            if self.pending.is_none() {
                                self.request(
                                    ui.ctx(),
                                    key,
                                    pos.clone(),
                                    settings.lichess_token.clone(),
                                );
                            }
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Frage Lichess …");
                            });
                        }
                        return action;
                    }
                }
            }
        };
        match result {
            Ok(ex) => {
                if let Some(m) = Self::table(ui, &ex) {
                    action = Some(ExplorerAction::Play(m));
                }
            }
            Err(e) => {
                ui.label(RichText::new(e).weak());
            }
        }
        action
    }

    fn local_query(&mut self, db: &Database, pos: &Chess) -> Explorer {
        let fresh = matches!(&self.local, Some((id, v, _)) if *id == db.id && *v == db.version);
        if !fresh {
            self.local = Some((db.id, db.version, LocalIndex::build(&db.games)));
        }
        self.local
            .as_ref()
            .map(|l| l.2.query(pos))
            .unwrap_or_default()
    }

    /// Filter für Lichess-Partien; `true`, wenn geändert.
    fn lichess_filter(&self, ui: &mut Ui, settings: &mut Settings) -> bool {
        let mut changed = false;
        egui::CollapsingHeader::new("Filter (Bedenkzeit, Elo)")
            .id_salt("explorer-filter")
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (key, name) in SPEEDS {
                        let mut on = settings.explorer_speeds.iter().any(|s| s == key);
                        if ui.checkbox(&mut on, name).changed() {
                            if on {
                                settings.explorer_speeds.push(key.into());
                            } else {
                                settings.explorer_speeds.retain(|s| s != key);
                            }
                            changed = true;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Elo:");
                    for r in RATINGS {
                        let mut on = settings.explorer_ratings.contains(&r);
                        if ui.checkbox(&mut on, format!("{r}+")).changed() {
                            if on {
                                settings.explorer_ratings.push(r);
                                settings.explorer_ratings.sort_unstable();
                            } else {
                                settings.explorer_ratings.retain(|x| *x != r);
                            }
                            changed = true;
                        }
                    }
                });
            });
        changed
    }

    /// Eingabe des Lichess-Tokens; `true`, wenn ein neuer gespeichert wurde.
    fn token_form(&mut self, ui: &mut Ui, settings: &mut Settings, error: Option<&str>) -> bool {
        if let Some(e) = error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        ui.label(
            "Lichess stellt seine Eröffnungsdatenbanken frei zur Verfügung, verlangt für \
             Abfragen aber einen persönlichen API-Token (kostenlos, keine Rechte nötig).",
        );
        ui.hyperlink_to("1. Token auf lichess.org erstellen", lichess::TOKEN_URL);
        ui.label("2. Token hier einfügen:");
        let mut saved = false;
        ui.horizontal(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.token_input)
                    .password(true)
                    .hint_text("lip_…")
                    .desired_width(200.0),
            );
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Speichern").clicked() || enter) && !self.token_input.trim().is_empty() {
                settings.lichess_token = self.token_input.trim().to_string();
                self.token_input.clear();
                self.rejected_token = None;
                self.cache.clear();
                saved = true;
            }
        });
        ui.label(
            RichText::new("Der Token wird in den ChessMan-Einstellungen gespeichert.")
                .weak()
                .small(),
        );
        ui.label(
            RichText::new("Ohne Internet: Quelle „Datenbank …“ wählen.")
                .weak()
                .small(),
        );
        saved
    }

    /// Zugtabelle und Partien; gibt den angeklickten Zug zurück.
    fn table(ui: &mut Ui, ex: &Explorer) -> Option<Move> {
        let mut played = None;
        if let Some((eco, name)) = &ex.opening {
            ui.label(RichText::new(format!("{eco} {name}")).strong());
        }
        if ex.moves.is_empty() {
            ui.label(RichText::new("Keine Partien mit dieser Stellung.").weak());
            return None;
        }
        // Anteil je Zug bezogen auf alle gezählten Züge (in Analysen kann eine
        // Partie mehrere Fortsetzungen als Varianten enthalten)
        let total = ex.moves.iter().map(|m| m.games).sum::<u64>().max(1);
        egui::ScrollArea::vertical()
            .id_salt("explorer-moves")
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("explorer-grid")
                    .striped(true)
                    .num_columns(5)
                    .spacing([8.0, 3.0])
                    .show(ui, |ui| {
                        ui.strong("Zug");
                        ui.strong("Partien");
                        ui.strong("");
                        ui.strong("Weiß / Remis / Schwarz");
                        ui.strong("Ø Elo");
                        ui.end_row();
                        for m in &ex.moves {
                            let resp = ui.add_enabled(
                                m.mv.is_some(),
                                egui::Button::selectable(false, RichText::new(&m.san).strong()),
                            );
                            if resp.on_hover_text("Zug ausführen").clicked() {
                                played = m.mv;
                            }
                            ui.label(format_count(m.games));
                            ui.label(
                                RichText::new(format!(
                                    "{:.0} %",
                                    100.0 * m.games as f32 / total as f32
                                ))
                                .weak(),
                            );
                            result_bar(ui, &m.stats);
                            ui.label(m.average_rating.map(|r| r.to_string()).unwrap_or_default());
                            ui.end_row();
                        }
                        ui.label(RichText::new("Σ").strong());
                        ui.label(format_count(ex.games));
                        ui.label("");
                        result_bar(ui, &ex.stats);
                        ui.label("");
                        ui.end_row();
                    });
                if !ex.top_games.is_empty() {
                    ui.add_space(6.0);
                    ui.strong("Partien");
                    for g in &ex.top_games {
                        let elo = |r: Option<u32>| r.map(|r| format!(" ({r})")).unwrap_or_default();
                        let text = format!(
                            "{}{} – {}{}  {}{}{}",
                            g.white,
                            elo(g.white_rating),
                            g.black,
                            elo(g.black_rating),
                            g.result,
                            g.year.map(|y| format!("  {y}")).unwrap_or_default(),
                            g.san
                                .as_ref()
                                .map(|s| format!("  · {s}"))
                                .unwrap_or_default(),
                        );
                        if g.id.is_empty() {
                            ui.label(text);
                        } else {
                            ui.hyperlink_to(text, format!("https://lichess.org/{}", g.id))
                                .on_hover_text("Partie auf lichess.org öffnen");
                        }
                    }
                }
            });
        played
    }
}

fn format_count(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// Balken Weiß/Remis/Schwarz mit Prozentzahlen.
fn result_bar(ui: &mut Ui, stats: &Stats) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(150.0, 16.0), Sense::hover());
    let (w, d, b) = stats.percent();
    if stats.total() == 0 {
        return;
    }
    let painter = ui.painter_at(rect);
    let parts = [
        (w, Color32::from_gray(235), Color32::BLACK),
        (d, Color32::from_gray(140), Color32::WHITE),
        (b, Color32::from_gray(40), Color32::WHITE),
    ];
    let mut x = rect.left();
    for (p, fill, text) in parts {
        let width = rect.width() * p / 100.0;
        let r = Rect::from_min_size(egui::pos2(x, rect.top()), Vec2::new(width, rect.height()));
        painter.rect_filled(r, CornerRadius::ZERO, fill);
        if width > 26.0 {
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                format!("{p:.0}"),
                egui::FontId::proportional(11.0),
                text,
            );
        }
        x += width;
    }
    resp.on_hover_text(format!(
        "Weiß gewinnt {w:.1} %, Remis {d:.1} %, Schwarz gewinnt {b:.1} %"
    ));
}
