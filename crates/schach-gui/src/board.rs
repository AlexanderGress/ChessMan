//! Das 2D-Schachbrett: Zeichnen, Ziehen mit der Maus, Umwandlungsauswahl.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, ImageSource, Pos2, Rect, Sense, Stroke, Ui, Vec2,
    include_image,
};
use schach_core::{
    Chess, Color, Move, Piece, Position, Role, Square, find_moves, legal_moves_from, move_squares,
};

const LIGHT: Color32 = Color32::from_rgb(0xF0, 0xD9, 0xB5);
const DARK: Color32 = Color32::from_rgb(0xB5, 0x88, 0x63);
const LAST_MOVE: Color32 = Color32::from_rgba_unmultiplied_const(0x9b, 0xc7, 0x00, 0x69);
const SELECTED: Color32 = Color32::from_rgba_unmultiplied_const(0x14, 0x55, 0x1e, 0x80);
const TARGET: Color32 = Color32::from_rgba_unmultiplied_const(0x14, 0x55, 0x1e, 0x80);
const CHECK: Color32 = Color32::from_rgba_unmultiplied_const(0xc8, 0x10, 0x10, 0xb0);

/// Bild einer Figur (Satz „cburnett“, GPLv2+, Colin M.L. Burnett).
pub fn piece_image(piece: Piece) -> ImageSource<'static> {
    use Color::*;
    use Role::*;
    match (piece.color, piece.role) {
        (White, King) => include_image!("../assets/pieces/wK.svg"),
        (White, Queen) => include_image!("../assets/pieces/wQ.svg"),
        (White, Rook) => include_image!("../assets/pieces/wR.svg"),
        (White, Bishop) => include_image!("../assets/pieces/wB.svg"),
        (White, Knight) => include_image!("../assets/pieces/wN.svg"),
        (White, Pawn) => include_image!("../assets/pieces/wP.svg"),
        (Black, King) => include_image!("../assets/pieces/bK.svg"),
        (Black, Queen) => include_image!("../assets/pieces/bQ.svg"),
        (Black, Rook) => include_image!("../assets/pieces/bR.svg"),
        (Black, Bishop) => include_image!("../assets/pieces/bB.svg"),
        (Black, Knight) => include_image!("../assets/pieces/bN.svg"),
        (Black, Pawn) => include_image!("../assets/pieces/bP.svg"),
    }
}

/// Zustand des Brett-Widgets (Auswahl, laufendes Ziehen, Umwandlung).
#[derive(Default)]
pub struct BoardView {
    /// Brett von Schwarz aus gesehen.
    pub flipped: bool,
    selected: Option<Square>,
    drag_from: Option<Square>,
    promotion: Option<(Square, Square)>,
}

impl BoardView {
    /// Auswahl und offene Umwandlung verwerfen (z. B. nach Stellungswechsel).
    pub fn reset_interaction(&mut self) {
        self.selected = None;
        self.drag_from = None;
        self.promotion = None;
    }

    /// Brett zeichnen. Gibt einen Zug zurück, wenn der Benutzer einen legalen
    /// Zug ausgeführt hat.
    /// `arrows`: Pfeile (von, nach, Farbe), z. B. die besten Engine-Züge.
    /// `marks`: farbig hinterlegte Felder (z. B. aus `[%csl]`-Kommentaren).
    pub fn show(
        &mut self,
        ui: &mut Ui,
        pos: &Chess,
        last_move: Option<&Move>,
        arrows: &[(Square, Square, Color32)],
        marks: &[(Square, Color32)],
    ) -> Option<Move> {
        let side = ui.available_size().min_elem().max(160.0);
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
        let sq = side / 8.0;
        let geo = Geometry {
            rect,
            sq,
            flipped: self.flipped,
        };
        let painter = ui.painter_at(rect);
        let mut played = None;

        // --- Eingabe ---
        let pointer = response.interact_pointer_pos().or(response.hover_pos());
        let own_piece = |s: Square| pos.board().color_at(s) == Some(pos.turn());

        if self.promotion.is_none() {
            if response.drag_started()
                && let Some(s) = pointer.and_then(|p| geo.square_at(p))
                && own_piece(s)
            {
                self.drag_from = Some(s);
                self.selected = Some(s);
            }
            if response.drag_stopped()
                && let Some(from) = self.drag_from.take()
            {
                match pointer.and_then(|p| geo.square_at(p)) {
                    Some(to) if to != from => played = self.try_move(pos, from, to),
                    _ => {}
                }
            }
            if response.clicked()
                && let Some(s) = pointer.and_then(|p| geo.square_at(p))
            {
                match self.selected {
                    Some(from) if !find_moves(pos, from, s).is_empty() => {
                        played = self.try_move(pos, from, s)
                    }
                    _ if own_piece(s) && self.selected != Some(s) => self.selected = Some(s),
                    _ => self.selected = None,
                }
            }
            if response.secondary_clicked() {
                self.selected = None;
            }
        }

        // --- Zeichnen ---
        for s in Square::ALL {
            let light = s.is_light();
            painter.rect_filled(
                geo.square_rect(s),
                CornerRadius::ZERO,
                if light { LIGHT } else { DARK },
            );
        }
        if let Some((from, to)) = last_move.and_then(move_squares) {
            painter.rect_filled(geo.square_rect(from), CornerRadius::ZERO, LAST_MOVE);
            painter.rect_filled(geo.square_rect(to), CornerRadius::ZERO, LAST_MOVE);
        }
        for &(s, color) in marks {
            painter.rect_filled(
                geo.square_rect(s),
                CornerRadius::ZERO,
                color.gamma_multiply(0.55),
            );
        }
        if let Some(s) = self.selected {
            painter.rect_filled(geo.square_rect(s), CornerRadius::ZERO, SELECTED);
        }
        if pos.is_check()
            && let Some(k) = pos.board().king_of(pos.turn())
        {
            let r = geo.square_rect(k);
            painter.circle_filled(r.center(), sq * 0.45, CHECK);
        }

        // Koordinaten am Rand
        let font = FontId::proportional(sq * 0.16);
        for i in 0..8u32 {
            let file = Square::from_coords(
                schach_core::File::new(i),
                if self.flipped {
                    schach_core::Rank::Eighth
                } else {
                    schach_core::Rank::First
                },
            );
            let r = geo.square_rect(file);
            let c = if file.is_light() { DARK } else { LIGHT };
            painter.text(
                r.right_bottom() + Vec2::new(-2.0, -1.0),
                Align2::RIGHT_BOTTOM,
                file.file().char(),
                font.clone(),
                c,
            );
            let rank = Square::from_coords(
                if self.flipped {
                    schach_core::File::H
                } else {
                    schach_core::File::A
                },
                schach_core::Rank::new(i),
            );
            let r = geo.square_rect(rank);
            let c = if rank.is_light() { DARK } else { LIGHT };
            painter.text(
                r.left_top() + Vec2::new(2.0, 1.0),
                Align2::LEFT_TOP,
                rank.rank().char(),
                font.clone(),
                c,
            );
        }

        // Figuren
        for (s, piece) in pos.board().clone() {
            if self.drag_from == Some(s) {
                continue;
            }
            egui::Image::new(piece_image(piece)).paint_at(ui, geo.square_rect(s));
        }

        // Zielfelder der ausgewählten Figur
        if let Some(from) = self.selected {
            for m in legal_moves_from(pos, from) {
                if let Some((_, to)) = move_squares(&m) {
                    let r = geo.square_rect(to);
                    if pos.board().piece_at(to).is_some() || m.is_en_passant() {
                        painter.circle_stroke(
                            r.center(),
                            sq * 0.44,
                            Stroke::new(sq * 0.07, TARGET),
                        );
                    } else {
                        painter.circle_filled(r.center(), sq * 0.15, TARGET);
                    }
                }
            }
        }

        // Pfeile (gleiche Züge werden nebeneinander gezeichnet)
        for (i, &(from, to, color)) in arrows.iter().enumerate() {
            let same: Vec<usize> = (0..arrows.len())
                .filter(|&j| arrows[j].0 == from && arrows[j].1 == to)
                .collect();
            let rank = same.iter().position(|&j| j == i).unwrap_or(0) as f32;
            let offset = (rank - (same.len() as f32 - 1.0) / 2.0) * sq * 0.2;
            draw_arrow(
                &painter,
                geo.square_rect(from).center(),
                geo.square_rect(to).center(),
                sq,
                offset,
                color,
            );
        }

        // Gezogene Figur folgt der Maus
        if let (Some(from), Some(p)) = (self.drag_from, ui.ctx().pointer_latest_pos())
            && let Some(piece) = pos.board().piece_at(from)
        {
            let r = Rect::from_center_size(p, Vec2::splat(sq * 1.1));
            egui::Image::new(piece_image(piece)).paint_at(ui, r);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.hovered()
            && pointer
                .and_then(|p| geo.square_at(p))
                .is_some_and(own_piece)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        // Umwandlung: Figur auswählen
        if let Some((from, to)) = self.promotion {
            played = self.promotion_dialog(ui, &geo, pos, from, to).or(played);
        }

        played
    }

    fn try_move(&mut self, pos: &Chess, from: Square, to: Square) -> Option<Move> {
        let moves = find_moves(pos, from, to);
        self.selected = None;
        match moves.len() {
            0 => None,
            1 => Some(moves[0]),
            _ => {
                self.promotion = Some((from, to));
                None
            }
        }
    }

    fn promotion_dialog(
        &mut self,
        ui: &mut Ui,
        geo: &Geometry,
        pos: &Chess,
        from: Square,
        to: Square,
    ) -> Option<Move> {
        let color = pos.turn();
        let target = geo.square_rect(to);
        // Vier Felder in Richtung Brettmitte
        let down = target.center().y < geo.rect.center().y;
        let painter = ui.painter_at(geo.rect);
        painter.rect_filled(geo.rect, CornerRadius::ZERO, Color32::from_black_alpha(110));
        let mut chosen = None;
        for (i, role) in [Role::Queen, Role::Knight, Role::Rook, Role::Bishop]
            .into_iter()
            .enumerate()
        {
            let offset = geo.sq * i as f32 * if down { 1.0 } else { -1.0 };
            let r = target.translate(Vec2::new(0.0, offset));
            let resp = ui.interact(r, ui.scope_id().with(("promo", i)), Sense::click());
            let bg = if resp.hovered() {
                Color32::from_gray(235)
            } else {
                Color32::from_gray(200)
            };
            painter.rect_filled(r.shrink(1.0), CornerRadius::same(6), bg);
            egui::Image::new(piece_image(Piece { color, role })).paint_at(ui, r.shrink(3.0));
            if resp.clicked() {
                chosen = Some(role);
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.promotion = None;
            return None;
        }
        let role = chosen?;
        self.promotion = None;
        find_moves(pos, from, to)
            .into_iter()
            .find(|m| m.promotion() == Some(role))
    }
}

/// Pfeil von `a` nach `b`; `offset` verschiebt ihn quer zur Richtung.
fn draw_arrow(painter: &egui::Painter, a: Pos2, b: Pos2, sq: f32, offset: f32, color: Color32) {
    let dir = (b - a).normalized();
    let normal = Vec2::new(-dir.y, dir.x);
    let a = a + normal * offset + dir * sq * 0.15;
    let b = b + normal * offset;
    let color = color.gamma_multiply(0.8);
    let width = sq * 0.16;
    let head_len = sq * 0.42;
    let head_w = sq * 0.38;
    let base = b - dir * head_len;
    painter.line_segment([a, base], Stroke::new(width, color));
    painter.add(egui::Shape::convex_polygon(
        vec![b, base + normal * head_w, base - normal * head_w],
        color,
        Stroke::NONE,
    ));
}

struct Geometry {
    rect: Rect,
    sq: f32,
    flipped: bool,
}

impl Geometry {
    fn square_rect(&self, s: Square) -> Rect {
        let (f, r) = (
            f32::from(s.file().to_u32() as u8),
            f32::from(s.rank().to_u32() as u8),
        );
        let (x, y) = if self.flipped {
            (7.0 - f, r)
        } else {
            (f, 7.0 - r)
        };
        Rect::from_min_size(
            self.rect.min + Vec2::new(x * self.sq, y * self.sq),
            Vec2::splat(self.sq),
        )
    }

    fn square_at(&self, p: Pos2) -> Option<Square> {
        if !self.rect.contains(p) {
            return None;
        }
        let x = ((p.x - self.rect.min.x) / self.sq).floor().clamp(0.0, 7.0) as u32;
        let y = ((p.y - self.rect.min.y) / self.sq).floor().clamp(0.0, 7.0) as u32;
        let (f, r) = if self.flipped { (7 - x, y) } else { (x, 7 - y) };
        Some(Square::from_coords(
            schach_core::File::new(f),
            schach_core::Rank::new(r),
        ))
    }
}
