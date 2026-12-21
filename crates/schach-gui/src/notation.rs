//! Notationsfenster: Hauptlinie, Varianten und Kommentare, anklickbar.

use eframe::egui::{self, Color32, RichText, Ui};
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

/// Ein Absatz: Hauptlinie (Tiefe 0) oder eine Variante erster Ebene (eingerückt).
struct Paragraph {
    variation: bool,
    items: Vec<Item>,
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

fn move_label(game: &Game, id: NodeId, force_number: bool) -> String {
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

/// Variante inline (mit Klammern für tiefere Ebenen).
fn inline_line(game: &Game, from: NodeId, mut force: bool, items: &mut Vec<Item>) {
    let mut node = from;
    while let Some(&main) = game.children(node).first() {
        force = push_move(game, main, force, items);
        for &var in &game.children(node)[1..] {
            items.push(Item::Text("(".into()));
            let f = push_move(game, var, true, items);
            inline_line(game, var, f, items);
            items.push(Item::Text(")".into()));
            force = true;
        }
        node = main;
    }
}

fn paragraphs(game: &Game) -> Vec<Paragraph> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let root_comment = graphics::strip(&game.node(ROOT).comment);
    if !root_comment.is_empty() {
        cur.push(Item::Comment(root_comment));
    }
    let mut node = ROOT;
    let mut force = true;
    while let Some(&main) = game.children(node).first() {
        force = push_move(game, main, force, &mut cur);
        let vars = &game.children(node)[1..];
        if !vars.is_empty() {
            out.push(Paragraph {
                variation: false,
                items: std::mem::take(&mut cur),
            });
            for &var in vars {
                let mut items = Vec::new();
                let f = push_move(game, var, true, &mut items);
                inline_line(game, var, f, &mut items);
                out.push(Paragraph {
                    variation: true,
                    items,
                });
            }
            force = true;
        }
        node = main;
    }
    if let Some(result) = game.header("Result").filter(|r| *r != "*") {
        cur.push(Item::Text(result.to_string()));
    }
    if !cur.is_empty() {
        out.push(Paragraph {
            variation: false,
            items: cur,
        });
    }
    out
}

/// Notation anzeigen; gibt die Aktion zurück, die der Benutzer ausgelöst hat.
pub fn show(ui: &mut Ui, game: &Game, scroll_to_current: bool) -> Option<NotationAction> {
    let mut action = None;
    let current = game.current();
    let comment_color = Color32::from_rgb(0x2e, 0x7d, 0x32);
    let variation_color = ui.visuals().weak_text_color();

    for para in paragraphs(game) {
        let mut draw = |ui: &mut Ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for item in &para.items {
                    match item {
                        Item::Move { id, label } => {
                            let mut text = RichText::new(label);
                            if !para.variation {
                                text = text.strong();
                            }
                            let resp = ui.selectable_label(*id == current, text);
                            if *id == current && scroll_to_current {
                                resp.scroll_to_me(Some(egui::Align::Center));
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
                            ui.label(RichText::new(t).color(variation_color));
                        }
                        Item::Comment(c) => {
                            ui.label(RichText::new(c).italics().color(comment_color));
                        }
                    }
                }
            });
        };
        if para.variation {
            ui.indent("var", |ui| {
                ui.visuals_mut().override_text_color = Some(variation_color);
                draw(ui)
            });
        } else {
            draw(ui);
        }
    }
    if game.children(ROOT).is_empty() {
        ui.label(RichText::new("Noch keine Züge. Ziehe eine Figur auf dem Brett.").weak());
    }
    action
}
