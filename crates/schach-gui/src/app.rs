//! Hauptfenster: Reiter für Organizer, Partielisten und Bretter.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Key, RichText, Ui};
use schach_core::{Color, KnownOutcome, Position, fen_of};
use schach_formats::{graphics, pgn};
use schach_game::Game;

use crate::analysis::{Analysis, AnalysisAction};
use crate::board::BoardView;
use crate::branch::{BranchAction, BranchChooser};
use crate::engines::{EngineManager, ManagerChange};
use crate::explorer::{ExplorerAction, ExplorerPanel};
use crate::gamelist::{GameList, GameListAction};
use crate::library::{Database, DbKind};
use crate::notation::{self, NotationAction};
use crate::organizer::{LoadedInfo, Organizer, OrganizerAction};
use crate::settings::{Settings, Slot};
use crate::updates::{Installed, Updater};

/// Inhalt eines Reiters.
enum TabKind {
    Organizer,
    /// Partieliste der Datenbank mit dieser Kennung.
    Games {
        db: usize,
        list: GameList,
    },
    Board(BoardTab),
}

struct Tab {
    /// Eindeutige Kennung (auch für die Engine-Analyse der Partie).
    id: usize,
    kind: TabKind,
}

/// Brett-Reiter: eine Partie einer Datenbank.
struct BoardTab {
    db: usize,
    game: usize,
    view: BoardView,
    /// Nach Navigation die Notation zum aktuellen Zug scrollen.
    scroll_notation: bool,
    /// Offenes Auswahlfenster an einer Abzweigung.
    branch: Option<BranchChooser>,
}

impl BoardTab {
    fn after_navigation(&mut self) {
        self.view.reset_interaction();
        self.scroll_notation = true;
        self.branch = None;
    }

    /// Einen Zug vor. An einer Abzweigung öffnet sich zuerst das
    /// Auswahlfenster; ist es schon offen, geht es mit der Auswahl weiter.
    fn step_forward(&mut self, game: &mut Game) {
        if let Some(id) = self.branch.as_ref().and_then(|c| c.chosen(game)) {
            game.go_to(id);
            self.after_navigation();
            return;
        }
        self.branch = BranchChooser::at_current(game);
        if self.branch.is_some() {
            self.scroll_notation = true;
        } else if game.forward() {
            self.after_navigation();
        }
    }

    /// Auswahlfenster verwerfen, wenn es nicht mehr zur Stellung passt.
    fn drop_stale_branch(&mut self, game: &Game) {
        if self.branch.as_ref().is_some_and(|c| !c.is_valid(game)) {
            self.branch = None;
        }
    }
}

/// Offene Rückfrage wegen ungespeicherter Änderungen.
enum CloseRequest {
    /// Reiter schließen; dabei würde diese Datenbank geschlossen.
    Tab { tab: usize, db: usize },
    /// Programm beenden.
    App,
}

pub struct App {
    /// Geöffnete (geladene) Datenbanken.
    dbs: Vec<Database>,
    tabs: Vec<Tab>,
    /// Index des sichtbaren Reiters.
    active: usize,
    next_id: usize,
    organizer: Organizer,
    status: String,
    /// Offener Dialog „Stellung aus FEN“ mit dem eingegebenen Text.
    fen_dialog: Option<String>,
    close_request: Option<CloseRequest>,
    /// Beenden trotz ungespeicherter Änderungen wurde bestätigt.
    quit_confirmed: bool,
    settings: Settings,
    /// Analyse je Platz (CPU, GPU), Index = `Slot::index`.
    analyses: [Analysis; 2],
    engine_manager: EngineManager,
    updater: Updater,
    explorer: ExplorerPanel,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        let mut app = Self::with_settings(Settings::load());
        // Datei von der Kommandozeile (auch „Öffnen mit“ unter Windows)
        if let Some(path) = std::env::args_os().nth(1).map(PathBuf::from) {
            if path.is_dir() {
                app.add_folder(&path);
            } else {
                app.open_database(path);
            }
        }
        app
    }

    fn with_settings(settings: Settings) -> Self {
        Self {
            dbs: Vec::new(),
            tabs: vec![Tab {
                id: 0,
                kind: TabKind::Organizer,
            }],
            active: 0,
            next_id: 1,
            organizer: Organizer::default(),
            status: "Bereit.".into(),
            fen_dialog: None,
            close_request: None,
            quit_confirmed: false,
            settings,
            analyses: Default::default(),
            engine_manager: EngineManager::default(),
            updater: Updater::default(),
            explorer: ExplorerPanel::default(),
        }
    }

    fn new_id(&mut self) -> usize {
        self.next_id += 1;
        self.next_id
    }

    // ----- Datenbanken -------------------------------------------------

    fn db_index(&self, id: usize) -> Option<usize> {
        self.dbs.iter().position(|d| d.id == id)
    }

    fn db(&self, id: usize) -> Option<&Database> {
        self.dbs.iter().find(|d| d.id == id)
    }

    /// Datenbank des sichtbaren Reiters (Partieliste oder Brett).
    fn active_db(&self) -> Option<usize> {
        match &self.tabs.get(self.active)?.kind {
            TabKind::Organizer => None,
            TabKind::Games { db, .. } => Some(*db),
            TabKind::Board(b) => Some(b.db),
        }
    }

    /// Datenbank öffnen (falls nötig laden), im Organizer merken und ihre
    /// Partieliste zeigen.
    fn open_database(&mut self, path: PathBuf) {
        let id = match self.dbs.iter().find(|d| d.path.as_deref() == Some(&path)) {
            Some(d) => d.id,
            None => {
                let id = self.new_id();
                match Database::load(id, &path) {
                    Ok((db, note)) => {
                        self.status = format!(
                            "{} Partien aus {} geladen{}.",
                            db.games.len(),
                            path.file_name().unwrap_or_default().to_string_lossy(),
                            note.map(|n| format!(", {n}")).unwrap_or_default()
                        );
                        self.dbs.push(db);
                        id
                    }
                    Err(e) => {
                        self.status = format!("Öffnen fehlgeschlagen: {e}");
                        return;
                    }
                }
            }
        };
        let count = self.db(id).map(|d| d.games.len());
        if self.settings.remember_database(&path, count) {
            self.save_settings();
        }
        self.show_game_list(id);
    }

    /// Reiter mit der Partieliste der Datenbank zeigen (vorhandenen oder neuen).
    fn show_game_list(&mut self, db: usize) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(&t.kind, TabKind::Games { db: d, .. } if *d == db))
        {
            self.active = i;
            return;
        }
        let id = self.new_id();
        self.tabs.push(Tab {
            id,
            kind: TabKind::Games {
                db,
                list: GameList::default(),
            },
        });
        self.active = self.tabs.len() - 1;
    }

    /// Partie im Brett-Reiter zeigen (vorhandenen oder neuen).
    fn open_game(&mut self, db: usize, game: usize) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| matches!(&t.kind, TabKind::Board(b) if b.db == db && b.game == game))
        {
            self.active = i;
            return;
        }
        let id = self.new_id();
        let mut tab = BoardTab {
            db,
            game,
            view: BoardView::default(),
            scroll_notation: true,
            branch: None,
        };
        tab.after_navigation();
        // Neue Reiter direkt hinter dem aktuellen einfügen
        let at = (self.active + 1).min(self.tabs.len());
        self.tabs.insert(
            at,
            Tab {
                id,
                kind: TabKind::Board(tab),
            },
        );
        self.active = at;
    }

    /// Datenbank für neue Partien: die des sichtbaren Reiters, sonst
    /// „Neue Partien“ (ohne Datei).
    fn target_db(&mut self) -> usize {
        if let Some(db) = self.active_db() {
            return db;
        }
        if let Some(d) = self.dbs.iter().find(|d| d.kind == DbKind::Scratch) {
            return d.id;
        }
        let id = self.new_id();
        self.dbs.push(Database::scratch(id));
        id
    }

    fn add_game(&mut self, game: Game) {
        let db = self.target_db();
        let Some(di) = self.db_index(db) else { return };
        let d = &mut self.dbs[di];
        d.games.push(game);
        let n = d.games.len() - 1;
        if d.kind != DbKind::Scratch {
            d.dirty = true;
        }
        self.status = format!("Neue Partie Nr. {} in „{}“ angelegt.", n + 1, d.name);
        self.open_game(db, n);
    }

    fn add_database_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter(
                "Schachdatenbanken (PGN, ChessBase)",
                &["pgn", "PGN", "cbh", "CBH", "cbv", "CBV"],
            )
            .add_filter("PGN", &["pgn", "PGN"])
            .add_filter("ChessBase (CBH, CBV)", &["cbh", "CBH", "cbv", "CBV"])
            .add_filter("Alle Dateien", &["*"]);
        if let Some(dir) = self.last_dir() {
            dialog = dialog.set_directory(dir);
        }
        // Mehrere Dateien auf einmal: nur in den Organizer aufnehmen
        match dialog.pick_files() {
            Some(mut paths) if paths.len() == 1 => self.open_database(paths.remove(0)),
            Some(paths) if !paths.is_empty() => {
                for p in &paths {
                    self.settings.remember_database(p, None);
                }
                self.save_settings();
                self.active = 0;
                self.status = format!("{} Datenbanken in den Organizer aufgenommen.", paths.len());
            }
            _ => {}
        }
    }

    /// Ordner wählen und alle Datenbanken darin in den Organizer aufnehmen.
    fn add_folder_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = self.last_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(dir) = dialog.pick_folder() else {
            return;
        };
        self.add_folder(&dir);
    }

    fn add_folder(&mut self, dir: &Path) {
        let found = crate::library::scan_folder(dir);
        let before = self.settings.databases.len();
        for p in &found {
            let count = crate::library::quick_count(p);
            self.settings.remember_database(p, count);
        }
        let new = self.settings.databases.len() - before;
        self.save_settings();
        self.active = 0;
        self.status = if found.is_empty() {
            format!("Keine Datenbanken in {} gefunden.", dir.display())
        } else {
            format!(
                "{} Datenbanken in {} gefunden, davon {new} neu im Organizer.",
                found.len(),
                dir.display()
            )
        };
    }

    fn create_database_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("PGN", &["pgn"])
            .set_file_name("Neue Datenbank.pgn");
        if let Some(dir) = self.last_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(path) = dialog.save_file() else {
            return;
        };
        if let Err(e) = std::fs::write(&path, "") {
            self.status = format!("Anlegen fehlgeschlagen: {e}");
            return;
        }
        self.open_database(path);
    }

    /// Ordner der zuletzt gemerkten Datenbank (Startordner für Dialoge).
    fn last_dir(&self) -> Option<PathBuf> {
        self.settings
            .databases
            .last()
            .and_then(|d| d.path.parent())
            .map(Path::to_path_buf)
    }

    /// Datenbank speichern: PGN direkt, sonst (ChessBase, neu) als PGN unter
    /// neuem Namen. Gibt `true` zurück, wenn gespeichert wurde.
    ///
    /// Die Engines ruhen solange, sonst öffnet sich der Speichern-Dialog des
    /// Betriebssystems unter voller CPU-/GPU-Last nur langsam.
    fn save_db(&mut self, id: usize, ask_path: bool) -> bool {
        self.suspend_analyses(true);
        let saved = self.save_db_inner(id, ask_path);
        self.suspend_analyses(false);
        saved
    }

    fn suspend_analyses(&mut self, on: bool) {
        for a in &mut self.analyses {
            a.set_suspended(on);
        }
    }

    fn save_db_inner(&mut self, id: usize, ask_path: bool) -> bool {
        let Some(di) = self.db_index(id) else {
            return false;
        };
        let path = if self.dbs[di].can_save_in_place() && !ask_path {
            self.dbs[di].path.clone()
        } else {
            let d = &self.dbs[di];
            let mut dialog = rfd::FileDialog::new().add_filter("PGN", &["pgn"]);
            if let Some(dir) = d.path.as_deref().and_then(Path::parent) {
                dialog = dialog.set_directory(dir);
            } else if let Some(dir) = self.last_dir() {
                dialog = dialog.set_directory(dir);
            }
            dialog = dialog.set_file_name(format!("{}.pgn", d.name));
            dialog.save_file()
        };
        let Some(path) = path else {
            return false;
        };
        let d = &mut self.dbs[di];
        match d.save_as(&path) {
            Ok(()) => {
                self.status = format!(
                    "{} Partien gespeichert in {}.",
                    d.games.len(),
                    path.display()
                );
                let count = Some(d.games.len());
                self.settings.remember_database(&path, count);
                self.save_settings();
                true
            }
            Err(e) => {
                self.status = format!("Fehler beim Speichern: {e}");
                false
            }
        }
    }

    /// Datenbanken entladen, die kein Reiter mehr zeigt (nur ungeänderte).
    fn unload_unused(&mut self) {
        let used: Vec<usize> = self
            .tabs
            .iter()
            .filter_map(|t| match &t.kind {
                TabKind::Games { db, .. } => Some(*db),
                TabKind::Board(b) => Some(b.db),
                TabKind::Organizer => None,
            })
            .collect();
        self.dbs.retain(|d| used.contains(&d.id) || d.dirty);
    }

    // ----- Reiter --------------------------------------------------------

    /// Datenbank, die beim Schließen dieses Reiters niemand mehr zeigt.
    fn orphaned_by_close(&self, tab: usize) -> Option<usize> {
        let db = match &self.tabs[tab].kind {
            TabKind::Games { db, .. } => *db,
            TabKind::Board(b) => b.db,
            TabKind::Organizer => return None,
        };
        let still_used = self.tabs.iter().enumerate().any(|(i, t)| {
            i != tab
                && match &t.kind {
                    TabKind::Games { db: d, .. } => *d == db,
                    TabKind::Board(b) => b.db == db,
                    TabKind::Organizer => false,
                }
        });
        (!still_used).then_some(db)
    }

    fn request_close_tab(&mut self, tab: usize) {
        if let Some(db) = self.orphaned_by_close(tab)
            && self.db(db).is_some_and(|d| d.dirty)
        {
            self.active = tab;
            self.close_request = Some(CloseRequest::Tab {
                tab: self.tabs[tab].id,
                db,
            });
            return;
        }
        self.close_tab(tab, false);
    }

    /// Reiter schließen; `discard`: die dabei verwaiste Datenbank verwerfen.
    /// Mit dem letzten Brett enden auch die Engines.
    fn close_tab(&mut self, tab: usize, discard: bool) {
        if matches!(self.tabs[tab].kind, TabKind::Organizer) {
            return;
        }
        let orphan = self.orphaned_by_close(tab);
        let closed = self.tabs.remove(tab);
        if self.active >= tab && self.active > 0 {
            self.active -= 1;
        }
        if discard && let Some(db) = orphan {
            self.dbs.retain(|d| d.id != db);
        }
        self.unload_unused();
        if matches!(closed.kind, TabKind::Board(_)) {
            let boards_left = self
                .tabs
                .iter()
                .any(|t| matches!(t.kind, TabKind::Board(_)));
            for a in &mut self.analyses {
                if boards_left {
                    a.game_closed(closed.id);
                } else {
                    a.shutdown();
                }
            }
        }
    }

    fn tab_title(&self, tab: &Tab) -> String {
        match &tab.kind {
            TabKind::Organizer => "🗄 Datenbanken".into(),
            TabKind::Games { db, .. } => match self.db(*db) {
                Some(d) => format!("{}{}", d.name, if d.dirty { " ●" } else { "" }),
                None => "?".into(),
            },
            TabKind::Board(b) => {
                let Some(g) = self.db(b.db).and_then(|d| d.games.get(b.game)) else {
                    return "?".into();
                };
                let name = |k| g.header(k).filter(|v| !v.is_empty() && *v != "?");
                match (name("White"), name("Black")) {
                    (Some(w), Some(bl)) => format!("♟ {w} – {bl}"),
                    (Some(w), None) => format!("♟ {w}"),
                    (None, Some(bl)) => format!("♟ ? – {bl}"),
                    (None, None) => format!("♟ Partie {}", b.game + 1),
                }
            }
        }
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let mut select = None;
        let mut close = None;
        egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, tab) in self.tabs.iter().enumerate() {
                        let mut title = self.tab_title(tab);
                        if title.chars().count() > 34 {
                            title = title.chars().take(32).collect::<String>() + "…";
                        }
                        let active = i == self.active;
                        let text = if active {
                            RichText::new(title).strong()
                        } else {
                            RichText::new(title)
                        };
                        let resp = ui.selectable_label(active, text);
                        if resp.clicked() {
                            select = Some(i);
                        }
                        if resp.middle_clicked() {
                            close = Some(i);
                        }
                        if !matches!(tab.kind, TabKind::Organizer)
                            && ui
                                .small_button("✕")
                                .on_hover_text("Reiter schließen")
                                .clicked()
                        {
                            close = Some(i);
                        }
                        ui.separator();
                    }
                });
            });
        if let Some(i) = select {
            self.active = i;
        }
        if let Some(i) = close {
            self.request_close_tab(i);
        }
    }

    // ----- Brett-Reiter ---------------------------------------------------

    /// Brett-Reiter und Datenbank des sichtbaren Reiters.
    fn board_parts(&mut self) -> Option<(&mut BoardTab, &mut Database)> {
        let TabKind::Board(b) = &mut self.tabs.get_mut(self.active)?.kind else {
            return None;
        };
        let d = self.dbs.iter_mut().find(|d| d.id == b.db)?;
        (b.game < d.games.len()).then_some((b, d))
    }

    /// (Kennung, Partie) des sichtbaren Bretts für die Analyse.
    fn board_target(&self) -> Option<(usize, &Game)> {
        board_target_of(&self.tabs, self.active, &self.dbs)
    }

    fn board_game(&self) -> Option<&Game> {
        self.board_target().map(|(_, g)| g)
    }

    /// Änderung an der Partie: Datenbank als ungespeichert markieren.
    /// Zug in der Partie ausführen; nur ein neuer Zug ändert die Datenbank
    /// (ein vorhandener wird bloß nachgespielt).
    fn play_move(db: &mut Database, game: usize, m: &schach_core::Move) {
        let g = &mut db.games[game];
        let before = g.node_count();
        g.play(m);
        if g.node_count() != before {
            Self::mark_dirty(db);
        }
    }

    fn mark_dirty(db: &mut Database) {
        db.dirty = true;
        db.version += 1;
    }

    fn handle_keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let ctrl_s = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S));
        if ctrl_s && let Some(db) = self.active_db() {
            self.save_db(db, false);
        }
        if !matches!(
            self.tabs.get(self.active).map(|t| &t.kind),
            Some(TabKind::Board(_))
        ) {
            return;
        }
        // Tasten hier abfangen, damit sie nicht zusätzlich einen fokussierten
        // Knopf auslösen oder den Fokus verschieben.
        let none = egui::Modifiers::NONE;
        let branch_open = match self.board_parts() {
            Some((b, d)) => {
                b.drop_stale_branch(&d.games[b.game]);
                b.branch.is_some()
            }
            None => false,
        };
        if branch_open {
            // Sonst wandert mit ↑/↓ auch der Tastaturfokus
            ui.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        let (space, left, right, home, end) = ui.input_mut(|i| {
            // Gehaltene Taste: am Auswahlfenster anhalten statt hindurchlaufen
            let held = branch_open
                && !i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            key: Key::ArrowRight,
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                });
            (
                i.consume_key(none, Key::Space),
                i.consume_key(none, Key::ArrowLeft),
                i.consume_key(none, Key::ArrowRight) && !held,
                i.consume_key(none, Key::Home),
                i.consume_key(none, Key::End),
            )
        });
        // Diese Tasten gehören nur bei offenem Auswahlfenster der Navigation
        let (up, down, enter, escape) = if branch_open {
            ui.input_mut(|i| {
                (
                    i.consume_key(none, Key::ArrowUp),
                    i.consume_key(none, Key::ArrowDown),
                    i.consume_key(none, Key::Enter),
                    i.consume_key(none, Key::Escape),
                )
            })
        } else {
            (false, false, false, false)
        };
        if space {
            self.toggle_analysis(ui.ctx());
        }
        let Some((b, d)) = self.board_parts() else {
            return;
        };
        let g = &mut d.games[b.game];
        if let Some(c) = &mut b.branch {
            if up {
                c.select_previous(g);
            }
            if down {
                c.select_next(g);
            }
        }
        if right || enter {
            b.step_forward(g);
        } else if branch_open && (left || escape) {
            b.branch = None;
        } else if left && g.back() {
            b.after_navigation();
        }
        if home {
            g.go_start();
        }
        if end {
            g.go_end();
        }
        if home || end {
            b.after_navigation();
        }
    }

    fn side_panel(&mut self, ui: &mut Ui) {
        let explorer_open = self.settings.show_explorer;
        let mut toggle_explorer = false;
        self.side_panel_inner(ui, explorer_open, &mut toggle_explorer);
        if toggle_explorer {
            self.settings.show_explorer = !self.settings.show_explorer;
            self.save_settings();
        }
    }

    fn side_panel_inner(&mut self, ui: &mut Ui, explorer_open: bool, toggle_explorer: &mut bool) {
        let Some((b, d)) = self.board_parts() else {
            return;
        };
        let g = &d.games[b.game];
        ui.heading(format!(
            "{} – {}",
            g.header("White").unwrap_or("?"),
            g.header("Black").unwrap_or("?")
        ));
        let mut info: Vec<String> = ["Event", "Date", "ECO", "Annotator"]
            .iter()
            .filter_map(|k| {
                g.header(k)
                    .filter(|v| !v.is_empty() && *v != "?" && !v.starts_with("????"))
                    .map(str::to_string)
            })
            .collect();
        info.push(format!("{} · Partie {}", d.name, b.game + 1));
        ui.label(RichText::new(info.join(" · ")).weak());

        // Navigation
        ui.horizontal(|ui| {
            let g = &mut d.games[b.game];
            let mut nav = false;
            if ui.button("⏮").on_hover_text("Anfang (Pos1)").clicked() {
                g.go_start();
                nav = true;
            }
            if ui.button("◀").on_hover_text("Zurück (←)").clicked() {
                nav |= g.back();
            }
            if ui.button("▶").on_hover_text("Vor (→)").clicked() {
                b.step_forward(g);
            }
            if ui.button("⏭").on_hover_text("Ende (Ende)").clicked() {
                g.go_end();
                nav = true;
            }
            if ui.button("⟳").on_hover_text("Brett drehen").clicked() {
                b.view.flipped = !b.view.flipped;
            }
            if ui
                .selectable_label(explorer_open, "Eröffnungen")
                .on_hover_text("Eröffnungsfenster ein-/ausblenden")
                .clicked()
            {
                *toggle_explorer = true;
            }
            if nav {
                b.after_navigation();
            }
        });
        ui.separator();

        let avail = ui.available_height();
        let comment_height = 90.0;
        let notation = egui::ScrollArea::vertical()
            .id_salt("notation")
            .max_height((avail - comment_height - 30.0).max(100.0))
            .auto_shrink(false)
            .show(ui, |ui| {
                let scroll = std::mem::take(&mut b.scroll_notation);
                let out = notation::show(ui, &d.games[b.game], scroll);
                if let Some(action) = out.action {
                    let g = &mut d.games[b.game];
                    match action {
                        NotationAction::GoTo(id) => g.go_to(id),
                        NotationAction::Promote(id) => g.promote_variation(id),
                        NotationAction::DeleteFrom(id) => g.delete_from(id),
                    }
                    if !matches!(action, NotationAction::GoTo(_)) {
                        Self::mark_dirty(d);
                    }
                    b.view.reset_interaction();
                }
                out.current_rect
            });
        let g = &mut d.games[b.game];
        b.drop_stale_branch(g);
        if let Some(chooser) = &mut b.branch {
            // Ist der aktuelle Zug weggescrollt, bleibt das Fenster am Rand
            let anchor = notation.inner_rect.clamp(notation.inner.left_bottom());
            let anchor = egui::Rect::from_min_size(anchor, egui::Vec2::ZERO);
            match chooser.show(ui, g, anchor) {
                None => {}
                Some(BranchAction::Choose(id)) => {
                    g.go_to(id);
                    b.after_navigation();
                }
                Some(BranchAction::Close) => b.branch = None,
            }
        }
        ui.separator();

        // Kommentar zum aktuellen Zug
        let g = &mut d.games[b.game];
        let current = g.current();
        ui.label(if current == schach_game::ROOT {
            "Kommentar vor der Partie:"
        } else {
            "Kommentar zum Zug:"
        });
        let resp = ui.add(
            egui::TextEdit::multiline(&mut g.node_mut(current).comment)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        if resp.changed() {
            Self::mark_dirty(d);
        }
    }

    fn explorer_panel(&mut self, ui: &mut Ui) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let TabKind::Board(b) = &tab.kind else {
            return;
        };
        let db = self.dbs.iter().find(|d| d.id == b.db);
        let Some(pos) = db
            .and_then(|d| d.games.get(b.game))
            .map(|g| g.current_position().clone())
        else {
            return;
        };
        match self.explorer.show(ui, &pos, db, &mut self.settings) {
            None => {}
            Some(ExplorerAction::SettingsChanged) => self.save_settings(),
            Some(ExplorerAction::Play(m)) => {
                if let Some((b, d)) = self.board_parts() {
                    Self::play_move(d, b.game, &m);
                    b.after_navigation();
                }
            }
        }
    }

    fn board_central(&mut self, ui: &mut Ui) {
        let target = self.board_target().map(|(id, _)| id);
        // Bester Zug jeder laufenden Engine als Pfeil in ihrer Farbe
        let mut arrows = Vec::new();
        if let (Some(id), Some(game)) = (target, self.board_game())
            && self.settings.show_arrows
        {
            for slot in Slot::ALL {
                if let Some(m) = self.analyses[slot.index()].best_move(game, id)
                    && let Some((from, to)) = schach_core::move_squares(&m)
                {
                    arrows.push((from, to, color32(self.settings.slot_color(slot))));
                }
            }
        }
        let Some((b, d)) = self.board_parts() else {
            return;
        };
        let game = &mut d.games[b.game];
        let last = game.current_node().mv;
        let pos = game.current_position().clone();
        // Pfeile und Felder aus dem Kommentar zum aktuellen Zug
        let gfx = graphics::parse(&game.current_node().comment);
        arrows.extend(gfx.arrows.iter().map(|&(a, c, m)| (a, c, mark_color(m))));
        let marks: Vec<_> = gfx
            .squares
            .iter()
            .map(|&(s, m)| (s, mark_color(m)))
            .collect();
        let view = &mut b.view;
        let played = ui
            .vertical_centered(|ui| view.show(ui, &pos, last.as_ref(), &arrows, &marks))
            .inner;
        if let Some(m) = played {
            Self::play_move(d, b.game, &m);
            b.scroll_notation = true;
        }
    }

    // ----- Engines --------------------------------------------------------

    fn any_running(&self) -> bool {
        self.analyses.iter().any(|a| a.running)
    }

    fn any_computing(&self) -> bool {
        self.analyses.iter().any(|a| a.running && !a.paused)
    }

    fn toggle_label(&self) -> &'static str {
        if !self.any_running() {
            "Analyse starten"
        } else if self.any_computing() {
            "Analyse pausieren"
        } else {
            "Analyse fortsetzen"
        }
    }

    /// Leertaste: alle vorausgewählten Engines starten, danach alle laufenden
    /// gemeinsam pausieren bzw. fortsetzen.
    fn toggle_analysis(&mut self, ctx: &egui::Context) {
        if !self.any_running() {
            let mut started = false;
            for slot in Slot::ALL {
                if let Some(cfg) = self.settings.slot_config(slot).cloned() {
                    self.analyses[slot.index()].start(&cfg, ctx);
                    started = true;
                }
            }
            if !started {
                self.engine_manager.open = true;
                self.status = "Bitte zuerst eine Engine hinzufügen (z. B. stockfish.exe).".into();
            }
        } else if self.any_computing() {
            self.analyses
                .iter_mut()
                .filter(|a| a.running)
                .for_each(Analysis::pause);
        } else {
            self.analyses
                .iter_mut()
                .filter(|a| a.running)
                .for_each(Analysis::resume);
        }
    }

    /// Einen Platz einzeln starten, pausieren oder fortsetzen.
    fn toggle_slot(&mut self, slot: Slot, ctx: &egui::Context) {
        let a = &mut self.analyses[slot.index()];
        if !a.running {
            if let Some(cfg) = self.settings.slot_config(slot).cloned() {
                a.start(&cfg, ctx);
            }
        } else if a.paused {
            a.resume();
        } else {
            a.pause();
        }
    }

    fn stop_all(&mut self) {
        self.analyses.iter_mut().for_each(Analysis::stop);
    }

    /// Nach Änderungen an der Engine-Liste: jeder Platz läuft mit der Engine,
    /// die ihm jetzt zugeordnet ist (neu starten, wenn sie gewechselt hat).
    fn sync_slots(&mut self, ctx: &egui::Context) {
        for slot in Slot::ALL {
            let want = self.settings.slot_config(slot).cloned();
            let a = &mut self.analyses[slot.index()];
            if a.engine_path() == want.as_ref().map(|c| c.path.as_path()) {
                continue;
            }
            let was_running = a.running;
            a.shutdown();
            if let (true, Some(cfg)) = (was_running, want) {
                a.start(&cfg, ctx);
            }
        }
    }

    /// Neu installierte Engine-Version in die Einstellungen übernehmen.
    fn apply_installed(&mut self, inst: Installed, ctx: &egui::Context) {
        let note = crate::updates::apply_to_settings(&mut self.settings, &inst);
        self.settings.normalize();
        self.save_settings();
        // Der Pfad hat sich geändert: betroffene Plätze starten neu
        self.sync_slots(ctx);
        self.status = format!("{} ist eingerichtet.{note}", inst.name);
    }

    fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.status = format!("Einstellungen konnten nicht gespeichert werden: {e}");
        }
    }

    fn engine_panel(&mut self, ui: &mut Ui) {
        // Das Panel übernimmt sonst die Höhe seines Inhalts und springt, wenn
        // beim Navigieren kurz weniger Varianten da sind.
        ui.set_min_height(ui.available_height());
        ui.horizontal(|ui| {
            let label = if !self.any_running() {
                "▶ Analyse starten"
            } else if self.any_computing() {
                "Pause"
            } else {
                "▶ Fortsetzen"
            };
            if ui
                .button(label)
                .on_hover_text("Leertaste: alle vorausgewählten Engines")
                .clicked()
            {
                self.toggle_analysis(ui.ctx());
            }
            if self.any_running() && ui.button("⏹ Beenden").clicked() {
                self.stop_all();
            }
            if ui.button("Engines …").clicked() {
                self.engine_manager.open = true;
            }
            if ui.button("Updates …").clicked() {
                self.updater.open(ui.ctx());
            }
        });
        ui.separator();
        let mut actions = Vec::new();
        ui.columns(2, |cols| {
            for (slot, col) in Slot::ALL.into_iter().zip(cols.iter_mut()) {
                col.push_id(slot.index(), |ui| {
                    if let Some(a) = self.slot_panel(ui, slot) {
                        actions.push(a);
                    }
                });
            }
        });
        let Some((b, d)) = self.board_parts() else {
            return;
        };
        let mut note = None;
        for action in actions {
            let g = &mut d.games[b.game];
            let before = g.node_count();
            match action {
                AnalysisAction::Play(node, m) => {
                    g.go_to(node);
                    g.play(&m);
                    b.after_navigation();
                }
                AnalysisAction::InsertLine(node, moves) => {
                    let back = g.current();
                    g.go_to(node);
                    for m in &moves {
                        g.play(m);
                    }
                    g.go_to(back);
                    note = Some(format!("Variante mit {} Zügen übernommen.", moves.len()));
                }
            }
            if d.games[b.game].node_count() != before {
                Self::mark_dirty(d);
            }
        }
        if let Some(n) = note {
            self.status = n;
        }
    }

    /// Eine Spalte des Analysebereichs: Engine-Auswahl, Steuerung, Varianten.
    fn slot_panel(&mut self, ui: &mut Ui, slot: Slot) -> Option<AnalysisAction> {
        ui.horizontal(|ui| {
            // Farbe der Engine (Pfeil, Bewertung); anklicken zum Ändern
            let mut rgb = self.settings.slot_color(slot);
            if ui
                .color_edit_button_srgb(&mut rgb)
                .on_hover_text("Farbe dieser Engine (Pfeil und Bewertung)")
                .changed()
            {
                *self.settings.slot_color_mut(slot) = rgb;
                self.save_settings();
            }
            ui.label(
                RichText::new(format!("{}:", slot.label()))
                    .strong()
                    .color(color32(rgb)),
            );
            // Engine-Auswahl für diesen Platz
            let names: Vec<String> = self
                .settings
                .engines
                .iter()
                .map(|e| e.name.clone())
                .collect();
            let mut chosen = self.settings.slot(slot);
            let text = chosen
                .and_then(|i| names.get(i))
                .map_or("– keine –", |n| n.as_str());
            egui::ComboBox::from_id_salt("engine-select")
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, "– keine –");
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut chosen, Some(i), n);
                    }
                });
            if chosen != self.settings.slot(slot) {
                self.settings.set_slot(slot, chosen);
                self.save_settings();
                self.sync_slots(ui.ctx());
            }
            let Some(idx) = chosen else { return };

            let a = &self.analyses[slot.index()];
            let (label, hint) = match (a.running, a.paused) {
                (false, _) => ("▶", "Nur diese Engine starten"),
                (true, false) => ("Pause", "Diese Engine pausieren"),
                (true, true) => ("▶", "Diese Engine fortsetzen"),
            };
            if ui.small_button(label).on_hover_text(hint).clicked() {
                self.toggle_slot(slot, ui.ctx());
            }
            if self.analyses[slot.index()].running
                && ui
                    .small_button("⏹")
                    .on_hover_text("Diese Engine beenden")
                    .clicked()
            {
                self.analyses[slot.index()].stop();
            }

            // Anzahl Varianten
            let cfg = &mut self.settings.engines[idx];
            let mut multipv: i64 = cfg
                .options
                .get("MultiPV")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            if ui
                .add(
                    egui::DragValue::new(&mut multipv)
                        .range(1..=10)
                        .suffix(" Var."),
                )
                .on_hover_text("Anzahl der gezeigten Varianten (MultiPV)")
                .changed()
            {
                if multipv == 1 {
                    cfg.options.remove("MultiPV");
                } else {
                    cfg.options.insert("MultiPV".into(), multipv.to_string());
                }
                let cfg = cfg.clone();
                self.save_settings();
                for a in &mut self.analyses {
                    a.reconfigure(&cfg, ui.ctx());
                }
            }
        });
        if self.settings.slot(slot).is_none() {
            ui.label(RichText::new("Keine Engine ausgewählt.").weak());
            return None;
        }
        let color = color32(self.settings.slot_color(slot));
        let (id, game) = self.board_target()?;
        self.analyses[slot.index()].show(ui, game, id, color)
    }

    // ----- Menü, Dialoge, Statuszeile --------------------------------------

    fn menu(&mut self, ui: &mut Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("Datei", |ui| {
                if ui.button("Datenbank öffnen (PGN, ChessBase) …").clicked() {
                    self.add_database_dialog();
                }
                if ui.button("Ordner nach Datenbanken durchsuchen …").clicked() {
                    self.add_folder_dialog();
                }
                if ui.button("Neue Datenbank …").clicked() {
                    self.create_database_dialog();
                }
                if ui.button("Organizer zeigen").clicked() {
                    self.active = 0;
                }
                ui.separator();
                if ui.button("Neue Partie").clicked() {
                    self.add_game(Game::new());
                }
                if ui.button("Neue Partie aus FEN …").clicked() {
                    self.fen_dialog = Some(String::new());
                }
                ui.separator();
                let db = self.active_db();
                let in_place = db
                    .and_then(|d| self.db(d))
                    .is_some_and(Database::can_save_in_place);
                if ui
                    .add_enabled(
                        db.is_some(),
                        egui::Button::new("Datenbank speichern  (Strg+S)"),
                    )
                    .on_hover_text(if in_place {
                        "In die PGN-Datei schreiben"
                    } else {
                        "ChessBase und neue Partien werden als PGN gespeichert"
                    })
                    .clicked()
                    && let Some(db) = db
                {
                    self.save_db(db, false);
                }
                if ui
                    .add_enabled(
                        db.is_some(),
                        egui::Button::new("Datenbank speichern unter (PGN) …"),
                    )
                    .clicked()
                    && let Some(db) = db
                {
                    self.save_db(db, true);
                }
                ui.separator();
                let game = self.board_game();
                if ui
                    .add_enabled(game.is_some(), egui::Button::new("Partie als PGN kopieren"))
                    .clicked()
                    && let Some(g) = game
                {
                    ui.ctx().copy_text(pgn::write(g));
                    self.status = "PGN der Partie in die Zwischenablage kopiert.".into();
                }
                let game = self.board_game();
                if ui
                    .add_enabled(game.is_some(), egui::Button::new("FEN kopieren"))
                    .clicked()
                    && let Some(g) = game
                {
                    ui.ctx().copy_text(fen_of(g.current_position()));
                    self.status = "FEN in die Zwischenablage kopiert.".into();
                }
                ui.separator();
                if ui.button("Beenden").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Engine", |ui| {
                if ui
                    .button(format!("{}  (Leertaste)", self.toggle_label()))
                    .clicked()
                {
                    self.toggle_analysis(ui.ctx());
                }
                if self.any_running() && ui.button("Analyse beenden").clicked() {
                    self.stop_all();
                }
                if ui.button("Engines verwalten …").clicked() {
                    self.engine_manager.open = true;
                }
                if ui.button("Nach Engine-Updates suchen …").clicked() {
                    self.updater.open(ui.ctx());
                }
            });
            ui.menu_button("Ansicht", |ui| {
                if let Some((b, _)) = self.board_parts()
                    && ui.button("Brett drehen").clicked()
                {
                    b.view.flipped = !b.view.flipped;
                }
                if ui
                    .checkbox(&mut self.settings.show_arrows, "Engine-Pfeile anzeigen")
                    .changed()
                {
                    self.save_settings();
                }
                if ui
                    .checkbox(&mut self.settings.show_explorer, "Eröffnungsfenster")
                    .changed()
                {
                    self.save_settings();
                }
            });
        });
    }

    fn fen_dialog(&mut self, ui: &mut Ui) {
        let Some(text) = &mut self.fen_dialog else {
            return;
        };
        let mut open = true;
        let mut submit = None;
        egui::Window::new("Neue Partie aus FEN")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label("FEN der Stellung einfügen:");
                let resp = ui.add(egui::TextEdit::singleline(text).desired_width(460.0));
                resp.request_focus();
                let error = schach_core::position_from_fen(text).err();
                if let Some(e) = &error
                    && !text.trim().is_empty()
                {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                }
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if ui
                    .add_enabled(error.is_none(), egui::Button::new("Übernehmen"))
                    .clicked()
                    || (enter && error.is_none())
                {
                    submit = schach_core::position_from_fen(text).ok();
                }
            });
        if let Some(pos) = submit {
            let mut game = Game::from_position(pos);
            game.set_header("SetUp", "1");
            game.set_header("FEN", self.fen_dialog.take().unwrap_or_default().trim());
            self.add_game(game);
        } else if !open {
            self.fen_dialog = None;
        }
    }

    /// Rückfrage bei ungespeicherten Änderungen (Reiter schließen, Beenden).
    fn close_dialog(&mut self, ui: &mut Ui) {
        let Some(req) = &self.close_request else {
            return;
        };
        let dirty: Vec<(usize, String)> = match req {
            CloseRequest::Tab { db, .. } => self
                .db(*db)
                .map(|d| vec![(d.id, d.name.clone())])
                .unwrap_or_default(),
            CloseRequest::App => self
                .dbs
                .iter()
                .filter(|d| d.dirty)
                .map(|d| (d.id, d.name.clone()))
                .collect(),
        };
        let quitting = matches!(req, CloseRequest::App);
        let mut choice = None;
        egui::Modal::new(ui.scope_id().with("close-dialog")).show(ui.ctx(), |ui| {
            ui.set_width(380.0);
            ui.heading("Ungespeicherte Änderungen");
            ui.label(if dirty.len() == 1 {
                format!("Die Datenbank „{}“ wurde geändert.", dirty[0].1)
            } else {
                let names: Vec<_> = dirty.iter().map(|(_, n)| format!("„{n}“")).collect();
                format!("Diese Datenbanken wurden geändert: {}.", names.join(", "))
            });
            ui.label(
                RichText::new("ChessBase-Datenbanken und neue Partien werden als PGN gespeichert.")
                    .weak(),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Speichern").clicked() {
                    choice = Some(0);
                }
                if ui
                    .button(if quitting {
                        "Verwerfen und beenden"
                    } else {
                        "Verwerfen"
                    })
                    .clicked()
                {
                    choice = Some(1);
                }
                if ui.button("Abbrechen").clicked() {
                    choice = Some(2);
                }
            });
        });
        let Some(choice) = choice else { return };
        let req = self.close_request.take();
        if choice == 2 {
            return;
        }
        if choice == 0 {
            for (id, _) in &dirty {
                if !self.save_db(*id, false) {
                    return; // abgebrochen oder Fehler: nichts schließen
                }
            }
        }
        match req {
            Some(CloseRequest::Tab { tab, .. }) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                    self.close_tab(i, true);
                }
            }
            Some(CloseRequest::App) => {
                self.quit_confirmed = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if let Some(g) = self.board_game() {
                let pos = g.current_position();
                let state = match pos.outcome().known() {
                    Some(KnownOutcome::Decisive {
                        winner: Color::White,
                    }) => "Matt – Weiß gewinnt".to_string(),
                    Some(KnownOutcome::Decisive {
                        winner: Color::Black,
                    }) => "Matt – Schwarz gewinnt".to_string(),
                    Some(KnownOutcome::Draw) => {
                        "Remis (Patt oder ungenügendes Material)".to_string()
                    }
                    None => {
                        let side = if pos.turn() == Color::White {
                            "Weiß"
                        } else {
                            "Schwarz"
                        };
                        if pos.is_check() {
                            format!("{side} am Zug – Schach")
                        } else {
                            format!("{side} am Zug")
                        }
                    }
                };
                ui.label(RichText::new(state).strong());
                ui.separator();
                ui.label(RichText::new(fen_of(pos)).monospace().weak());
                ui.separator();
            }
            ui.label(&self.status);
        });
    }

    fn organizer_tab(&mut self, ui: &mut Ui) {
        let loaded: Vec<LoadedInfo> = self
            .dbs
            .iter()
            .filter_map(|d| {
                Some(LoadedInfo {
                    path: d.path.clone()?,
                    games: d.games.len(),
                    dirty: d.dirty,
                })
            })
            .collect();
        match self.organizer.show(ui, &self.settings.databases, &loaded) {
            None => {}
            Some(OrganizerAction::Open(path)) => self.open_database(path),
            Some(OrganizerAction::Remove(i)) => {
                let entry = self.settings.databases.remove(i);
                self.save_settings();
                self.status = format!(
                    "„{}“ aus dem Organizer entfernt (die Datei bleibt erhalten).",
                    crate::library::display_name(&entry.path)
                );
            }
            Some(OrganizerAction::Add) => self.add_database_dialog(),
            Some(OrganizerAction::AddFolder) => self.add_folder_dialog(),
            Some(OrganizerAction::Create) => self.create_database_dialog(),
        }
    }

    fn games_tab(&mut self, ui: &mut Ui) {
        let tab = self.active;
        let TabKind::Games { db, list } = &mut self.tabs[tab].kind else {
            return;
        };
        let db = *db;
        let Some(d) = self.dbs.iter().find(|d| d.id == db) else {
            return;
        };
        match list.show(ui, d) {
            None => {}
            Some(GameListAction::Open(i)) => self.open_game(db, i),
            Some(GameListAction::NewGame) => self.add_game(Game::new()),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        // Beenden mit ungespeicherten Änderungen: erst nachfragen
        if ui.ctx().input(|i| i.viewport().close_requested())
            && !self.quit_confirmed
            && self.dbs.iter().any(|d| d.dirty)
        {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_request = Some(CloseRequest::App);
        }
        self.active = self.active.min(self.tabs.len() - 1);

        self.handle_keys(ui);
        self.fen_dialog(ui);
        self.close_dialog(ui);
        // Auch während der Rückfrage „Ungespeicherte Änderungen“ ruhen die Engines
        self.suspend_analyses(self.close_request.is_some());
        let target = board_target_of(&self.tabs, self.active, &self.dbs);
        for a in &mut self.analyses {
            a.update(target);
        }
        for slot in Slot::ALL {
            if let Some(cfg) = self.settings.slot_config(slot).cloned()
                && let Some(opts) = self.analyses[slot.index()].engine_options(&cfg)
            {
                self.engine_manager.remember_options(&cfg.path, opts);
            }
        }
        if let Some(inst) = self.updater.show(ui.ctx(), &self.settings) {
            self.apply_installed(inst, ui.ctx());
        }
        match self.engine_manager.show(ui.ctx(), &mut self.settings) {
            ManagerChange::None => {}
            ManagerChange::List => {
                self.settings.normalize();
                self.save_settings();
                self.sync_slots(ui.ctx());
            }
            ManagerChange::Options(i) => {
                self.save_settings();
                let cfg = self.settings.engines[i].clone();
                for a in &mut self.analyses {
                    a.reconfigure(&cfg, ui.ctx());
                }
            }
        }

        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        match self.tabs[self.active].kind {
            TabKind::Organizer => {
                egui::CentralPanel::default().show(ui, |ui| self.organizer_tab(ui));
            }
            TabKind::Games { .. } => {
                egui::CentralPanel::default().show(ui, |ui| self.games_tab(ui));
            }
            TabKind::Board(_) => {
                egui::Panel::bottom("engine")
                    .resizable(true)
                    .default_size(190.0)
                    .min_size(90.0)
                    .show(ui, |ui| self.engine_panel(ui));
                if self.settings.show_explorer {
                    egui::Panel::left("explorer")
                        .resizable(true)
                        .default_size(360.0)
                        .min_size(240.0)
                        .show(ui, |ui| self.explorer_panel(ui));
                }
                egui::Panel::right("notation")
                    .resizable(true)
                    .default_size(420.0)
                    .min_size(260.0)
                    .show(ui, |ui| self.side_panel(ui));
                egui::CentralPanel::default().show(ui, |ui| self.board_central(ui));
            }
        }
    }
}

/// (Reiter-Kennung, Partie) des Bretts im Reiter `active`, falls es eines ist.
fn board_target_of<'a>(
    tabs: &[Tab],
    active: usize,
    dbs: &'a [Database],
) -> Option<(usize, &'a Game)> {
    let tab = tabs.get(active)?;
    let TabKind::Board(b) = &tab.kind else {
        return None;
    };
    let db = dbs.iter().find(|d| d.id == b.db)?;
    Some((tab.id, db.games.get(b.game)?))
}

/// Farbe für Grafik-Kommentare (`[%cal]`/`[%csl]`).
fn mark_color(m: graphics::Mark) -> egui::Color32 {
    match m {
        graphics::Mark::Red => egui::Color32::from_rgb(0xd3, 0x2f, 0x2f),
        graphics::Mark::Green => egui::Color32::from_rgb(0x2e, 0x9d, 0x32),
        graphics::Mark::Yellow => egui::Color32::from_rgb(0xf9, 0xc8, 0x00),
        graphics::Mark::Blue => egui::Color32::from_rgb(0x15, 0x65, 0xc0),
    }
}

fn color32([r, g, b]: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::EngineConfig;
    use std::time::{Duration, Instant};

    /// App mit `boards` Brett-Reitern (Reiter 1, 2, …) und laufender Engine auf
    /// dem letzten. Engine aus SCHACH_TEST_ENGINE; ohne sie entfallen die Tests.
    fn app_with_engine(boards: usize) -> Option<App> {
        let path = std::env::var("SCHACH_TEST_ENGINE").ok()?;
        let mut app = App::with_settings(Settings::default());
        for _ in 0..boards {
            app.add_game(Game::new());
        }
        assert_eq!(app.tabs.len(), boards + 1);
        let cfg = EngineConfig {
            path: path.into(),
            ..Default::default()
        };
        app.analyses[0].start(&cfg, &egui::Context::default());
        update(&mut app);
        assert!(app.analyses[0].searching());
        Some(app)
    }

    fn update(app: &mut App) {
        let target = board_target_of(&app.tabs, app.active, &app.dbs);
        app.analyses[0].update(target);
    }

    #[test]
    fn letztes_brett_beendet_engine() {
        let Some(mut app) = app_with_engine(1) else {
            return;
        };
        app.close_tab(1, true);
        assert!(app.analyses[0].engine_path().is_none());
        assert!(!app.any_running());
    }

    #[test]
    fn engine_folgt_verbleibendem_brett() {
        let Some(mut app) = app_with_engine(2) else {
            return;
        };
        app.close_tab(2, true);
        assert!(
            !app.analyses[0].searching(),
            "alte Partie nicht weiterrechnen"
        );
        // Solange nur die Datenbankübersicht zu sehen ist, ruht die Engine
        app.active = 0;
        update(&mut app);
        assert!(!app.analyses[0].searching());
        app.active = 1;
        update(&mut app);
        assert!(app.analyses[0].searching(), "weiter mit der anderen Partie");
        let end = Instant::now() + Duration::from_secs(10);
        while app.analyses[0]
            .best_move(app.board_game().unwrap(), app.tabs[1].id)
            .is_none()
        {
            assert!(Instant::now() < end, "keine Variante zur anderen Partie");
            std::thread::sleep(Duration::from_millis(10));
            update(&mut app);
        }
    }

    #[test]
    fn anderes_brett_schliessen_stoert_analyse_nicht() {
        let Some(mut app) = app_with_engine(2) else {
            return;
        };
        app.close_tab(1, true);
        assert!(app.analyses[0].searching());
    }
}
