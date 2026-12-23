//! Engine-Analyse: steuert die laufende Engine und zeigt ihre Varianten.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use eframe::egui::{self, RichText, Ui};
use schach_core::{Chess, Color, Move, Position, fen_of, parse_uci, play, san_of, uci_of};
use schach_engine::{Engine, EngineEvent, EngineOption, InfoLine, ScoreBound};
use schach_game::{Game, NodeId};

use crate::settings::EngineConfig;

/// Was der Benutzer im Analysefenster ausgelöst hat.
pub enum AnalysisAction {
    /// Zug in der analysierten Stellung (Knoten) spielen.
    Play(NodeId, Move),
    /// Ganze Variante ab der analysierten Stellung in die Partie übernehmen.
    InsertLine(NodeId, Vec<Move>),
}

/// So lange bleiben die Varianten der vorigen Stellung nach einem
/// Stellungswechsel unverändert stehen, danach werden sie abgeblendet.
const STALE_GRACE: Duration = Duration::from_millis(250);

/// Varianten der zuvor analysierten Stellung. Sie überbrücken die Zeit bis zur
/// ersten Ausgabe zur neuen Stellung, damit die Anzeige beim Navigieren nicht
/// flackert.
struct StaleLines {
    pos: Chess,
    lines: BTreeMap<u32, InfoLine>,
    since: Instant,
}

#[derive(Default)]
pub struct Analysis {
    engine: Option<Engine>,
    /// Konfiguration, mit der die laufende Engine gestartet wurde.
    engine_cfg: Option<EngineConfig>,
    pub running: bool,
    /// Angehalten: Engine rechnet nicht, letzte Varianten bleiben sichtbar.
    pub paused: bool,
    /// Vom Programm vorübergehend angehalten (Speichern). Unabhängig von
    /// `paused`, damit eine Pause des Benutzers danach bestehen bleibt.
    suspended: bool,
    lines: BTreeMap<u32, InfoLine>,
    /// Analysierte Stellung: (Partie-Index, Knoten).
    target: Option<(usize, NodeId)>,
    /// Vorige Varianten; angezeigt, solange `lines` leer ist.
    stale: Option<StaleLines>,
    last_message: String,
    pub error: Option<String>,
}

impl Analysis {
    /// Optionen der laufenden Engine (für den Optionsdialog).
    pub fn engine_options(&self, cfg: &EngineConfig) -> Option<Vec<EngineOption>> {
        self.engine
            .as_ref()
            .filter(|_| self.engine_cfg.as_ref().is_some_and(|c| c.path == cfg.path))
            .map(|e| e.options.clone())
    }

    /// Pfad der laufenden Engine (`None`, wenn keine gestartet ist).
    pub fn engine_path(&self) -> Option<&std::path::Path> {
        self.engine_cfg.as_ref().map(|c| c.path.as_path())
    }

    /// Analyse starten (startet die Engine bei Bedarf).
    pub fn start(&mut self, cfg: &EngineConfig, ctx: &egui::Context) {
        self.error = None;
        if self.engine_cfg.as_ref() != Some(cfg) {
            self.engine = None;
            self.engine_cfg = None;
            let ctx = ctx.clone();
            match Engine::start(&cfg.path, move || ctx.request_repaint()) {
                Ok(mut e) => {
                    for (k, v) in &cfg.options {
                        if let Err(err) = e.set_option(k, Some(v)) {
                            self.error = Some(err.to_string());
                        }
                    }
                    self.engine = Some(e);
                    self.engine_cfg = Some(cfg.clone());
                }
                Err(e) => {
                    self.error = Some(e.to_string());
                    self.running = false;
                    return;
                }
            }
        }
        self.running = true;
        self.paused = false;
        self.target = None;
    }

    pub fn stop(&mut self) {
        if let Some(e) = &mut self.engine {
            let _ = e.stop();
        }
        self.running = false;
        self.paused = false;
        self.clear_lines();
    }

    fn clear_lines(&mut self) {
        self.lines.clear();
        self.stale = None;
    }

    /// Rechnen anhalten; Varianten bleiben stehen.
    pub fn pause(&mut self) {
        if let Some(e) = &mut self.engine {
            let _ = e.stop();
        }
        self.stale = None;
        self.paused = true;
    }

    /// Nach einer Pause weiterrechnen (in der dann aktuellen Stellung).
    pub fn resume(&mut self) {
        self.paused = false;
        self.target = None;
    }

    /// Für die Dauer des Speicherns anhalten (`true`) und danach weiterrechnen
    /// (`false`). Wer schon pausiert oder beendet war, bleibt es.
    pub fn set_suspended(&mut self, on: bool) {
        if self.suspended == on {
            return;
        }
        self.suspended = on;
        if on {
            if let Some(e) = &mut self.engine {
                let _ = e.stop();
            }
        } else if self.running && !self.paused {
            self.target = None;
        }
    }

    /// Das Brett mit dieser Kennung wurde geschlossen: nicht weiter daran
    /// rechnen. Die Engine bleibt bereit und folgt dem nächsten sichtbaren Brett.
    pub fn game_closed(&mut self, id: usize) {
        if self.target.is_none_or(|t| t.0 != id) {
            return;
        }
        if let Some(e) = &mut self.engine {
            let _ = e.stop();
        }
        self.target = None;
        self.clear_lines();
    }

    /// Engine-Prozess beenden (z. B. wenn ihre Einstellungen geändert wurden
    /// oder das letzte Brett geschlossen wird).
    pub fn shutdown(&mut self) {
        self.engine = None;
        self.engine_cfg = None;
        self.running = false;
        self.paused = false;
        self.clear_lines();
    }

    /// Neue Optionen übernehmen: laufende Engine neu konfigurieren.
    pub fn reconfigure(&mut self, cfg: &EngineConfig, ctx: &egui::Context) {
        let was_running = self.running;
        if self.engine_cfg.as_ref().is_some_and(|c| c.path == cfg.path) {
            self.shutdown();
            if was_running {
                self.start(cfg, ctx);
            }
        }
    }

    /// Jeden Frame aufrufen: Ausgaben abholen, bei Stellungswechsel neu analysieren.
    /// `target`: (Kennung der Partie, Partie) des sichtbaren Bretts; `None`,
    /// wenn gerade kein Brett angezeigt wird (dann wird nur gelesen).
    pub fn update(&mut self, target: Option<(usize, &Game)>) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        for ev in engine.poll() {
            match ev {
                EngineEvent::Info(info) if !info.pv.is_empty() || info.score.is_some() => {
                    // Bei neuer Tiefe veraltete Nebenvarianten entfernen
                    if info.multipv == 1 {
                        let depth = info.depth;
                        self.lines.retain(|&k, l| {
                            k == 1 || l.depth >= depth.map(|d| d.saturating_sub(1))
                        });
                    }
                    // Zeilen mit Schranke (lowerbound/upperbound) sind Zwischenstände
                    // mit oft verkürzter Variante: nur nehmen, solange nichts Besseres da ist.
                    if info.bound != ScoreBound::Exact
                        && (info.pv.len() <= 1 || self.lines.contains_key(&info.multipv))
                    {
                        continue;
                    }
                    self.lines.insert(info.multipv, info);
                }
                EngineEvent::Message(m) => self.last_message = m,
                EngineEvent::Terminated => {
                    self.error = Some("Die Engine hat sich beendet.".into());
                    self.engine = None;
                    self.engine_cfg = None;
                    self.running = false;
                    return;
                }
                _ => {}
            }
        }
        if !self.running || self.paused || self.suspended {
            return;
        }
        let Some((game_index, game)) = target else {
            return;
        };
        let want = (game_index, game.current());
        if self.target != Some(want) {
            let lines = std::mem::take(&mut self.lines);
            match self.target {
                Some((i, node)) if i == game_index && node < game.node_count() => {
                    // Beim schnellen Blättern ist `lines` oft noch leer: dann
                    // bleiben die zuletzt gezeigten Varianten stehen.
                    if !lines.is_empty() {
                        self.stale = Some(StaleLines {
                            pos: game.node(node).position.clone(),
                            lines,
                            since: Instant::now(),
                        });
                    }
                }
                _ => self.stale = None,
            }
            self.target = Some(want);
            if game.current_position().legal_moves().is_empty() {
                self.stale = None;
                let _ = engine.stop();
                return;
            }
            let start = game.start_position();
            let start_fen = (start != &Chess::default()).then(|| fen_of(start));
            let moves: Vec<String> = game
                .path_to(game.current())
                .iter()
                .filter_map(|&n| game.node(n).mv.as_ref().map(uci_of))
                .collect();
            if let Err(e) = engine.analyse(start_fen.as_deref(), &moves) {
                self.error = Some(e.to_string());
                self.running = false;
            }
        }
    }

    /// Bester Zug der Engine für die angezeigte Stellung (für den Pfeil).
    pub fn best_move(&self, game: &Game, game_index: usize) -> Option<Move> {
        let (gi, node) = self.target?;
        if !self.running || gi != game_index || node != game.current() {
            return None;
        }
        let line = self.lines.get(&1)?;
        let first = line.pv.first()?;
        parse_uci(&game.node(node).position, first)
    }

    /// Analysefenster zeichnen; `color` kennzeichnet die Engine.
    pub fn show(
        &self,
        ui: &mut Ui,
        game: &Game,
        game_index: usize,
        color: egui::Color32,
    ) -> Option<AnalysisAction> {
        let mut action = None;
        if let Some(err) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
        let (_, node) = self.target.filter(|t| t.0 == game_index && self.running)?;
        if self.paused || self.suspended {
            let text = if game.current() == node {
                "Pausiert"
            } else {
                "Pausiert – die Varianten gehören zu einer anderen Stellung als der angezeigten"
            };
            ui.label(RichText::new(text).weak());
        }
        if node >= game.node_count() {
            return None;
        }
        let pos = &game.node(node).position;
        if pos.legal_moves().is_empty() {
            ui.label(RichText::new("Partie ist beendet, nichts zu analysieren.").weak());
            return None;
        }

        // Bis zur ersten Ausgabe zur neuen Stellung die vorigen Varianten zeigen
        let stale = self.stale.as_ref().filter(|_| self.lines.is_empty());
        let (pos, lines) = stale.map_or((pos, &self.lines), |s| (&s.pos, &s.lines));
        let mut dimmed = false;
        if let Some(s) = stale {
            let age = s.since.elapsed();
            dimmed = age >= STALE_GRACE;
            if !dimmed {
                ui.ctx().request_repaint_after(STALE_GRACE - age);
            }
        }

        // Kopfzeile: Tiefe, Knoten, Geschwindigkeit
        if let Some(main) = lines.get(&1).filter(|_| !dimmed) {
            let mut parts = Vec::new();
            if let Some(d) = main.depth {
                parts.push(match main.seldepth {
                    Some(s) => format!("Tiefe {d}/{s}"),
                    None => format!("Tiefe {d}"),
                });
            }
            if let Some(n) = main.nodes {
                parts.push(format!("{} Knoten", human(n)));
            }
            if let Some(n) = main.nps {
                parts.push(format!("{}/s", human(n)));
            }
            if let Some(t) = main.time_ms {
                parts.push(format!("{:.1} s", t as f64 / 1000.0));
            }
            ui.label(RichText::new(parts.join(" · ")).weak());
        } else {
            ui.label(RichText::new("Engine rechnet …").weak());
        }

        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if dimmed {
                    ui.disable();
                }
                for line in lines.values() {
                    let moves = pv_moves(pos, &line.pv);
                    if moves.is_empty() {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        // Bewertung immer aus Sicht von Weiß
                        let score = line.score.map(|s| {
                            if pos.turn() == Color::Black {
                                s.negate()
                            } else {
                                s
                            }
                        });
                        let mut text = score.map(|s| s.display()).unwrap_or_else(|| "?".into());
                        if let Some((w, d, l)) = line.wdl {
                            let (w, l) = if pos.turn() == Color::Black {
                                (l, w)
                            } else {
                                (w, l)
                            };
                            text.push_str(&format!(
                                "  ({:.0}/{:.0}/{:.0}%)",
                                w as f64 / 10.0,
                                d as f64 / 10.0,
                                l as f64 / 10.0
                            ));
                        }
                        ui.add_sized(
                            [70.0, 18.0],
                            egui::Label::new(RichText::new(text).monospace().strong().color(color)),
                        );
                        if ui
                            .small_button("▶")
                            .on_hover_text("Ersten Zug spielen")
                            .clicked()
                        {
                            action = Some(AnalysisAction::Play(node, moves[0]));
                        }
                        if ui
                            .small_button("＋")
                            .on_hover_text("Variante in die Partie übernehmen")
                            .clicked()
                        {
                            action = Some(AnalysisAction::InsertLine(node, moves.clone()));
                        }
                        ui.add(egui::Label::new(pv_text(pos, &moves)).truncate());
                    });
                }
                if !self.last_message.is_empty() {
                    ui.label(RichText::new(&self.last_message).small().weak());
                }
            });
        // Vorige Varianten gehören nicht zur angezeigten Stellung: nicht anklickbar
        action.filter(|_| stale.is_none())
    }
}

/// UCI-Züge der Variante in legale Züge umwandeln (bricht beim ersten ungültigen ab).
fn pv_moves(pos: &Chess, pv: &[String]) -> Vec<Move> {
    let mut p = pos.clone();
    let mut out = Vec::new();
    for u in pv {
        let Some(m) = parse_uci(&p, u) else { break };
        p = play(&p, &m);
        out.push(m);
    }
    out
}

/// Variante in Kurznotation mit Zugnummern.
fn pv_text(pos: &Chess, moves: &[Move]) -> String {
    let mut p = pos.clone();
    let mut s = String::new();
    for (i, m) in moves.iter().enumerate() {
        let n = p.fullmoves().get();
        if p.turn() == Color::White {
            s.push_str(&format!("{n}. "));
        } else if i == 0 {
            s.push_str(&format!("{n}… "));
        }
        s.push_str(&san_of(&p, m));
        s.push(' ');
        p = play(&p, m);
    }
    s
}

fn human(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1}M", n as f64 / 1e6),
        _ => format!("{:.1}G", n as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Engine aus SCHACH_TEST_ENGINE; ohne sie entfallen die Tests.
    fn running_analysis(game: &Game) -> Option<Analysis> {
        let path = std::env::var("SCHACH_TEST_ENGINE").ok()?;
        let cfg = EngineConfig {
            path: path.into(),
            ..Default::default()
        };
        let mut a = Analysis::default();
        a.start(&cfg, &egui::Context::default());
        assert!(a.error.is_none(), "{:?}", a.error);
        assert!(wait_for_line(&mut a, game));
        Some(a)
    }

    fn wait_for_line(a: &mut Analysis, game: &Game) -> bool {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            a.update(Some((1, game)));
            if a.searching() && !a.lines.is_empty() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    impl Analysis {
        pub fn searching(&self) -> bool {
            self.engine.as_ref().is_some_and(Engine::is_searching)
        }
    }

    #[test]
    fn speichern_haelt_an_und_setzt_fort() {
        let game = Game::new();
        let Some(mut a) = running_analysis(&game) else {
            return;
        };
        a.set_suspended(true);
        a.update(Some((1, &game)));
        assert!(!a.searching());
        assert!(!a.lines.is_empty(), "Varianten bleiben sichtbar");
        a.set_suspended(false);
        assert!(wait_for_line(&mut a, &game), "rechnet danach weiter");
    }

    #[test]
    fn varianten_bleiben_beim_navigieren_stehen() {
        let mut game = Game::new();
        let Some(mut a) = running_analysis(&game) else {
            return;
        };
        let start = game.current_position().clone();
        let mv = parse_uci(&start, "e2e4").unwrap();
        game.play(&mv);
        a.update(Some((1, &game)));
        assert!(a.lines.is_empty());
        let stale = a.stale.as_ref().expect("vorige Varianten");
        assert!(!stale.lines.is_empty() && stale.pos == start);
        assert!(a.best_move(&game, 1).is_none(), "kein veralteter Pfeil");
        assert!(wait_for_line(&mut a, &game));

        // Andere Partie: nichts von der vorigen zeigen
        a.update(Some((2, &game)));
        assert!(a.lines.is_empty() && a.stale.is_none());
    }

    #[test]
    fn eigene_pause_ueberlebt_speichern() {
        let game = Game::new();
        let Some(mut a) = running_analysis(&game) else {
            return;
        };
        a.pause();
        a.set_suspended(true);
        a.set_suspended(false);
        a.update(Some((1, &game)));
        assert!(a.paused && !a.searching());
        assert!(a.target.is_some() && !a.lines.is_empty());
    }
}
