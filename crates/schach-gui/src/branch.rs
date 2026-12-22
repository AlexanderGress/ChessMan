//! Auswahlfenster an Abzweigungen im Variantenbaum.
//!
//! Beim Vorwärtsgehen (→) öffnet es sich, sobald es mehrere Fortsetzungen
//! gibt. ↑/↓ wählen eine Fortsetzung, → (oder Enter) spielt sie.

use eframe::egui::{self, Align2, Color32, Rect, RichText, Ui};
use schach_game::{Game, NodeId};

use crate::notation::{move_label, variation_color};

/// Halbzüge, die je Fortsetzung als Vorschau erscheinen.
const PREVIEW_PLIES: usize = 6;

/// Offene Auswahl: Fortsetzungen der Stellung `node`.
pub struct BranchChooser {
    node: NodeId,
    selected: usize,
    /// Schon mindestens einmal gezeichnet (der Klick, der das Fenster öffnet,
    /// darf es nicht gleich wieder schließen).
    shown: bool,
    scroll: bool,
}

pub enum BranchAction {
    Choose(NodeId),
    Close,
}

impl BranchChooser {
    /// Auswahl für die aktuelle Stellung, falls es dort eine Abzweigung gibt.
    /// Vorausgewählt ist die Hauptfortsetzung.
    pub fn at_current(game: &Game) -> Option<Self> {
        let node = game.current();
        (game.children(node).len() > 1).then_some(Self {
            node,
            selected: 0,
            shown: false,
            scroll: true,
        })
    }

    /// Passt die Auswahl noch zur Partie (Stellung nicht gewechselt, Varianten
    /// nicht gelöscht)?
    pub fn is_valid(&self, game: &Game) -> bool {
        let n = game.children(self.node).len();
        game.current() == self.node && n > 1 && self.selected < n
    }

    /// Auswahl verschieben, am Ende wieder von vorn.
    pub fn select_next(&mut self, game: &Game) {
        self.selected = (self.selected + 1) % game.children(self.node).len().max(1);
        self.scroll = true;
    }

    pub fn select_previous(&mut self, game: &Game) {
        let n = game.children(self.node).len().max(1);
        self.selected = (self.selected + n - 1) % n;
        self.scroll = true;
    }

    /// Die gewählte Fortsetzung.
    pub fn chosen(&self, game: &Game) -> Option<NodeId> {
        game.children(self.node).get(self.selected).copied()
    }

    /// Fenster unter `anchor` (dem aktuellen Zug in der Notation) zeigen.
    pub fn show(&mut self, ui: &Ui, game: &Game, anchor: Rect) -> Option<BranchAction> {
        let mut action = None;
        let area = egui::Area::new(ui.scope_id().with("branch-chooser"))
            .order(egui::Order::Foreground)
            .pivot(Align2::LEFT_TOP)
            .fixed_pos(anchor.left_bottom() + egui::vec2(0.0, 4.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    ui.label(RichText::new("Fortsetzung wählen").strong());
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (i, &id) in game.children(self.node).iter().enumerate() {
                                let selected = i == self.selected;
                                let resp = ui.selectable_label(
                                    selected,
                                    row_text(ui, game, id, i, selected),
                                );
                                if selected && self.scroll {
                                    resp.scroll_to_me(None);
                                }
                                if resp.clicked() {
                                    action = Some(BranchAction::Choose(id));
                                }
                            }
                        });
                    ui.label(
                        RichText::new("↑ ↓ wählen   → weiter   ← schließen")
                            .small()
                            .weak(),
                    );
                });
            });
        self.scroll = false;
        // Klick daneben schließt das Fenster
        let outside = ui.input(|i| {
            i.pointer.any_click()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if action.is_none() && self.shown && outside {
            action = Some(BranchAction::Close);
        }
        self.shown = true;
        action
    }
}

/// Eine Zeile: der Zug hervorgehoben, dahinter die nächsten Züge.
fn row_text(
    ui: &Ui,
    game: &Game,
    id: NodeId,
    index: usize,
    selected: bool,
) -> egui::text::LayoutJob {
    // Auf dem Auswahlbalken die dafür vorgesehene, gut lesbare Farbe
    let on_selection = ui.visuals().selection.stroke.color;
    let color = if selected {
        on_selection
    } else if index == 0 {
        ui.visuals().strong_text_color()
    } else {
        variation_color(ui.visuals().dark_mode, 1)
    };
    let font = egui::TextStyle::Button.resolve(ui.style());
    let format = |color: Color32| egui::TextFormat::simple(font.clone(), color);
    let mut job = egui::text::LayoutJob::default();
    job.append(&move_label(game, id, true), 0.0, format(color));
    let rest = preview(game, id);
    if !rest.is_empty() {
        let color = if selected {
            on_selection
        } else {
            ui.visuals().text_color()
        };
        job.append(&rest, 8.0, format(color));
    }
    job
}

/// Die Züge nach `id` entlang der Hauptfortsetzung, gekürzt.
fn preview(game: &Game, id: NodeId) -> String {
    let mut parts = Vec::new();
    let mut node = id;
    while let Some(&next) = game.children(node).first() {
        if parts.len() == PREVIEW_PLIES {
            parts.push("…".into());
            break;
        }
        parts.push(move_label(game, next, false));
        node = next;
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use schach_formats::pgn;

    fn game(text: &str) -> Game {
        let mut g = pgn::read(text).games.remove(0);
        g.go_start();
        g
    }

    #[test]
    fn nur_an_abzweigungen() {
        let mut g = game("1. e4 e5 (1... c5) (1... e6) 2. Nf3 *");
        assert!(BranchChooser::at_current(&g).is_none());
        g.forward();
        assert!(BranchChooser::at_current(&g).is_some());
        g.forward();
        assert!(BranchChooser::at_current(&g).is_none());
    }

    #[test]
    fn auswahl_laeuft_im_kreis() {
        let mut g = game("1. e4 e5 (1... c5) (1... e6) 2. Nf3 *");
        g.forward();
        let mut c = BranchChooser::at_current(&g).unwrap();
        let san = |c: &BranchChooser| g.node(c.chosen(&g).unwrap()).san.clone();
        assert_eq!(san(&c), "e5");
        c.select_next(&g);
        assert_eq!(san(&c), "c5");
        c.select_previous(&g);
        c.select_previous(&g);
        assert_eq!(san(&c), "e6");
        c.select_next(&g);
        assert_eq!(san(&c), "e5");
    }

    #[test]
    fn verfaellt_bei_stellungswechsel_und_loeschen() {
        let mut g = game("1. e4 e5 (1... c5) 2. Nf3 *");
        g.forward();
        let c = BranchChooser::at_current(&g).unwrap();
        assert!(c.is_valid(&g));
        g.forward();
        assert!(!c.is_valid(&g));
        g.back();
        g.delete_from(g.children(g.current())[1]);
        assert!(!c.is_valid(&g));
    }

    #[test]
    fn vorschau_wird_gekuerzt() {
        let g = game("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 *");
        assert_eq!(
            preview(&g, g.mainline()[0]),
            "e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 …"
        );
    }
}
