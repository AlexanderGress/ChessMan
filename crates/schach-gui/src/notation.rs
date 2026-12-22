//! Notationsfenster: Hauptlinie, Varianten und Kommentare, anklickbar.

use eframe::egui::{self, Color32, Rect, RichText, Ui};
use schach_formats::graphics;
use schach_game::{Game, NodeId, ROOT};

/// Was der Benutzer in der Notation angeklickt hat.
pub enum NotationAction {
    GoTo(NodeId),
    Promote(NodeId),
    DeleteFrom(NodeId),
}

enum Item {
    Move { id: NodeId, label: String },
    Text(String),
    Comment(String),
}

/// Ein Absatz: Stück einer Linie bis zur nächsten Abzweigung.
struct Paragraph {
    /// 0 = Hauptlinie, 1 = Variante, 2 = Variante in der Variante, ...
    depth: usize,
    /// Erster Absatz seiner Variante (sonst Fortsetzung nach einer Untervariante).
    start: bool,
    /// Kennung der Linie: ihr erster Zug (Hauptlinie: `ROOT`).
    line: NodeId,
    items: Vec<Item>,
}

/// Einrückung je Ebene; tiefere Ebenen rücken nicht weiter ein, damit in
/// schmalen Fenstern Platz für den Text bleibt.
const INDENT: f32 = 14.0;
const MAX_INDENT_LEVELS: usize = 6;

/// Farbe einer Variantenebene (ab 1). Grün bleibt den Kommentaren vorbehalten.
pub fn variation_color(dark_mode: bool, depth: usize) -> Color32 {
    const LIGHT: [Color32; 4] = [
        Color32::from_rgb(0x1a, 0x5f, 0xb4),
        Color32::from_rgb(0xa8, 0x47, 0x0c),
        Color32::from_rgb(0x86, 0x35, 0xa3),
        Color32::from_rgb(0x0b, 0x74, 0x7c),
    ];
    const DARK: [Color32; 4] = [
        Color32::from_rgb(0x7f, 0xb8, 0xf5),
        Color32::from_rgb(0xf2, 0xa5, 0x6b),
        Color32::from_rgb(0xd6, 0x9f, 0xec),
        Color32::from_rgb(0x66, 0xcd, 0xd3),
    ];
    let palette = if dark_mode { DARK } else { LIGHT };
    palette[depth.saturating_sub(1) % palette.len()]
}

/// Bewertungssymbol für eine NAG-Nummer.
pub fn nag_symbol(nag: u8) -> String {
    match nag {
        1 => "!".into(),
        2 => "?".into(),
        3 => "!!".into(),
        4 => "??".into(),
        5 => "!?".into(),
        6 => "?!".into(),
        7 => " □".into(),
        10 => " =".into(),
        13 => " ∞".into(),
        14 => " +=".into(),
        15 => " =+".into(),
        16 => " ±".into(),
        17 => " ∓".into(),
        18 => " +-".into(),
        19 => " -+".into(),
        22 | 23 => " ⨀".into(),
        n => format!(" ${n}"),
    }
}

pub fn move_label(game: &Game, id: NodeId, force_number: bool) -> String {
    let node = game.node(id);
    let n = game.move_number(id);
    let mut s = if game.is_white_move(id) {
        format!("{n}. {}", node.san)
    } else if force_number {
        format!("{n}… {}", node.san)
    } else {
        node.san.clone()
    };
    for &nag in &node.nags {
        s.push_str(&nag_symbol(nag));
    }
    s
}

fn push_move(game: &Game, id: NodeId, force: bool, items: &mut Vec<Item>) -> bool {
    let node = game.node(id);
    let pre = graphics::strip(&node.pre_comment);
    let has_pre = !pre.is_empty();
    if has_pre {
        items.push(Item::Comment(pre));
    }
    items.push(Item::Move {
        id,
        label: move_label(game, id, force || has_pre),
    });
    let comment = graphics::strip(&node.comment);
    if !comment.is_empty() {
        items.push(Item::Comment(comment));
        return true;
    }
    false
}

fn paragraphs(game: &Game) -> Vec<Paragraph> {
    let mut out = Vec::new();
    let mut items = Vec::new();
    let root_comment = graphics::strip(&game.node(ROOT).comment);
    if !root_comment.is_empty() {
        items.push(Item::Comment(root_comment));
    }
    push_line(game, ROOT, 0, true, items, &mut out);
    out
}

/// Linie ab `line` in Absätze zerlegen: nach jedem Zug mit Alternativen folgen
/// diese als eigene, eine Ebene tiefere Absätze. `items` enthält den schon
/// gesammelten Anfang der Linie, `force` erzwingt eine Zugnummer.
fn push_line(
    game: &Game,
    line: NodeId,
    depth: usize,
    mut force: bool,
    mut items: Vec<Item>,
    out: &mut Vec<Paragraph>,
) {
    let mut start = true;
    let mut node = line;
    while let Some((&main, vars)) = game.children(node).split_first() {
        force = push_move(game, main, force, &mut items);
        if !vars.is_empty() {
            out.push(Paragraph {
                depth,
                start,
                line,
                items: std::mem::take(&mut items),
            });
            start = false;
            for &var in vars {
                let mut first = Vec::new();
                let f = push_move(game, var, true, &mut first);
                push_line(game, var, depth + 1, f, first, out);
            }
            force = true;
        }
        node = main;
    }
    if line == ROOT
        && let Some(result) = game.header("Result").filter(|r| *r != "*")
    {
        items.push(Item::Text(result.to_string()));
    }
    if !items.is_empty() {
        out.push(Paragraph {
            depth,
            start,
            line,
            items,
        });
    }
}

/// Kennung der Linie, zu der `id` gehört (wie `Paragraph::line`).
fn line_of(game: &Game, id: NodeId) -> NodeId {
    let mut n = id;
    while let Some(p) = game.node(n).parent {
        if game.children(p).first() != Some(&n) {
            return n;
        }
        n = p;
    }
    ROOT
}

/// Ergebnis von [`show`].
pub struct NotationOutput {
    /// Aktion, die der Benutzer ausgelöst hat.
    pub action: Option<NotationAction>,
    /// Lage des aktuellen Zugs (am Partieanfang: Oberkante der Notation).
    pub current_rect: Rect,
}

/// Notation anzeigen.
pub fn show(ui: &mut Ui, game: &Game, scroll_to_current: bool) -> NotationOutput {
    let mut action = None;
    let mut current_rect = Rect::from_min_size(ui.max_rect().min, egui::Vec2::ZERO);
    let current = game.current();
    let current_line = line_of(game, current);
    let dark = ui.visuals().dark_mode;
    let comment_color = if dark {
        Color32::from_rgb(0x7c, 0xc4, 0x7f)
    } else {
        Color32::from_rgb(0x2e, 0x7d, 0x32)
    };

    // Absätze lückenlos setzen, damit die Balken der Ebenen durchlaufen
    let spacing = ui.spacing().item_spacing;
    ui.spacing_mut().item_spacing.y = 0.0;
    for para in paragraphs(game) {
        let levels = para.depth.min(MAX_INDENT_LEVELS);
        let color = variation_color(dark, para.depth);
        // Abstand vor jeder neuen Variante trennt sie von ihrer Vorgängerin
        let gap = if para.depth > 0 && para.start { 5 } else { 0 };
        let background = ui.painter().add(egui::Shape::Noop);
        let frame = egui::Frame::new().inner_margin(egui::Margin {
            left: (levels as f32 * INDENT) as i8,
            right: 0,
            top: gap + 1,
            bottom: 1,
        });
        let rect = frame
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, spacing.y);
                    for item in &para.items {
                        match item {
                            Item::Move { id, label } => {
                                let mut text = RichText::new(label);
                                // Hauptlinie und Anfang jeder Variante hervorheben
                                if para.depth == 0 {
                                    text = text.strong();
                                } else if *id != current {
                                    text = text.color(color);
                                }
                                if *id == para.line {
                                    text = text.underline();
                                }
                                let resp = ui.selectable_label(*id == current, text);
                                if *id == current {
                                    current_rect = resp.rect;
                                    if scroll_to_current {
                                        resp.scroll_to_me(Some(egui::Align::Center));
                                    }
                                }
                                if resp.clicked() {
                                    action = Some(NotationAction::GoTo(*id));
                                }
                                resp.context_menu(|ui| {
                                    if game.is_in_variation(*id)
                                        && ui.button("Variante hochstufen").clicked()
                                    {
                                        action = Some(NotationAction::Promote(*id));
                                    }
                                    if ui.button("Ab hier löschen").clicked() {
                                        action = Some(NotationAction::DeleteFrom(*id));
                                    }
                                });
                            }
                            Item::Text(t) => {
                                ui.label(RichText::new(t).strong());
                            }
                            Item::Comment(c) => {
                                ui.label(RichText::new(c).italics().color(comment_color));
                            }
                        }
                    }
                });
            })
            .response
            .rect;

        // Ein Balken je Ebene; der eigene beginnt bei jeder Variante neu
        let own_top = rect.top() + f32::from(gap);
        for level in 1..=levels {
            let own = level == levels;
            let x = rect.left() + (level as f32 - 1.0) * INDENT + 5.0;
            let top = if own { own_top } else { rect.top() };
            let c = if own {
                color
            } else {
                variation_color(dark, level)
            };
            ui.painter()
                .vline(x, top..=rect.bottom(), egui::Stroke::new(2.5, c));
        }
        // Die Variante, in der man gerade steht, leicht hinterlegen
        if para.depth > 0 && para.line == current_line {
            let area = Rect::from_min_max(
                egui::pos2(rect.left() + levels as f32 * INDENT - 6.0, own_top),
                rect.right_bottom(),
            );
            ui.painter().set(
                background,
                egui::Shape::rect_filled(area, 0.0, color.gamma_multiply(0.13)),
            );
        }
    }
    ui.spacing_mut().item_spacing = spacing;
    if game.children(ROOT).is_empty() {
        ui.label(RichText::new("Noch keine Züge. Ziehe eine Figur auf dem Brett.").weak());
    }
    NotationOutput {
        action,
        current_rect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schach_formats::pgn;

    fn absaetze(text: &str) -> Vec<(usize, bool, String)> {
        paragraphs(&pgn::read(text).games[0])
            .iter()
            .map(|p| {
                let words: Vec<_> = p
                    .items
                    .iter()
                    .map(|i| match i {
                        Item::Move { label, .. } => label.as_str(),
                        Item::Text(t) | Item::Comment(t) => t.as_str(),
                    })
                    .collect();
                (p.depth, p.start, words.join(" "))
            })
            .collect()
    }

    #[test]
    fn jede_variante_bekommt_einen_absatz() {
        let got =
            absaetze("1. e4 e5 (1... c5 2. Nf3 (2. c3 d5) 2... d6) (1... e6 2. d4) 2. Nf3 Nc6 1-0");
        let want = [
            (0, true, "1. e4 e5"),
            (1, true, "1… c5 2. Nf3"),
            (2, true, "2. c3 d5"),
            (1, false, "2… d6"),
            (1, true, "1… e6 2. d4"),
            (0, false, "2. Nf3 Nc6 1-0"),
        ];
        let want: Vec<_> = want.map(|(d, s, t)| (d, s, t.to_string())).into();
        assert_eq!(got, want);
    }

    #[test]
    fn linie_eines_zugs() {
        let g = &pgn::read("1. e4 e5 (1... c5 2. Nf3 (2. c3 d5) 2... d6) *").games[0];
        let c5 = g.children(g.mainline()[0])[1];
        let nf3 = g.children(c5)[0];
        let c3 = g.children(c5)[1];
        assert_eq!(line_of(g, ROOT), ROOT);
        assert_eq!(line_of(g, g.mainline()[1]), ROOT);
        assert_eq!(line_of(g, nf3), c5);
        assert_eq!(line_of(g, g.children(c3)[0]), c3);
    }
}
