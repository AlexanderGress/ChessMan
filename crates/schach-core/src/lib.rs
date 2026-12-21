//! Brett, Züge und Schachregeln.
//!
//! Dünne Schicht über [`shakmaty`]: Der Rest des Programms spricht nur mit
//! diesem Modul, damit die Regel-Bibliothek bei Bedarf austauschbar bleibt.

pub use shakmaty::{
    CastlingMode, Chess, Color, EnPassantMode, File, KnownOutcome, Move, Outcome, Piece, Position,
    Rank, Role, Square,
    fen::Fen,
    san::{San, SanPlus},
    uci::UciMove,
};

/// Fehler beim Einlesen einer Stellung.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenError(pub String);

impl std::fmt::Display for FenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ungültige FEN: {}", self.0)
    }
}

impl std::error::Error for FenError {}

/// Stellung aus einer FEN-Zeichenkette lesen.
pub fn position_from_fen(fen: &str) -> Result<Chess, FenError> {
    let fen: Fen = fen.trim().parse().map_err(|e| FenError(format!("{e}")))?;
    fen.into_position(CastlingMode::Standard)
        .map_err(|e| FenError(format!("{e}")))
}

/// FEN-Zeichenkette einer Stellung.
pub fn fen_of(pos: &Chess) -> String {
    Fen::from_position(pos, EnPassantMode::Legal).to_string()
}

/// Start- und Zielfeld eines Zuges, so wie ein Mensch ihn auf dem Brett zieht.
/// Bei der Rochade ist das Ziel das Feld des Königs (g1/c1/g8/c8).
pub fn move_squares(m: &Move) -> Option<(Square, Square)> {
    match m.to_uci(CastlingMode::Standard) {
        UciMove::Normal { from, to, .. } => Some((from, to)),
        _ => None,
    }
}

/// Alle legalen Züge, die auf `from` beginnen.
pub fn legal_moves_from(pos: &Chess, from: Square) -> Vec<Move> {
    pos.legal_moves()
        .into_iter()
        .filter(|m| move_squares(m).is_some_and(|(f, _)| f == from))
        .collect()
}

/// Legale Züge von `from` nach `to`. Mehrere Treffer gibt es nur bei
/// Bauernumwandlungen (einer je Figurentyp).
pub fn find_moves(pos: &Chess, from: Square, to: Square) -> Vec<Move> {
    legal_moves_from(pos, from)
        .into_iter()
        .filter(|m| move_squares(m).is_some_and(|(_, t)| t == to))
        .collect()
}

/// Zug in Standardnotation (SAN) mit Schach-/Mattzeichen, z. B. `Nf3`, `exd5+`.
pub fn san_of(pos: &Chess, m: &Move) -> String {
    SanPlus::from_move(pos.clone(), *m).to_string()
}

/// SAN-Zug in der gegebenen Stellung auflösen.
pub fn parse_san(pos: &Chess, san: &str) -> Option<Move> {
    let san: San = san.trim_end_matches(['+', '#', '!', '?']).parse().ok()?;
    san.to_move(pos).ok()
}

/// Zug in UCI-Schreibweise, z. B. `e2e4`, `e1g1`, `e7e8q`.
pub fn uci_of(m: &Move) -> String {
    m.to_uci(CastlingMode::Standard).to_string()
}

/// UCI-Zug in der gegebenen Stellung auflösen (prüft Legalität).
pub fn parse_uci(pos: &Chess, uci: &str) -> Option<Move> {
    let uci: UciMove = uci.parse().ok()?;
    uci.to_move(pos).ok()
}

/// Zug ausführen und die neue Stellung zurückgeben. Der Zug muss legal sein.
pub fn play(pos: &Chess, m: &Move) -> Chess {
    let mut next = pos.clone();
    next.play_unchecked(*m);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startstellung_hat_20_zuege() {
        assert_eq!(Chess::default().legal_moves().len(), 20);
    }

    #[test]
    fn rochade_wird_als_koenigszug_erkannt() {
        let pos = position_from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        let moves = find_moves(&pos, Square::E1, Square::G1);
        assert_eq!(moves.len(), 1);
        assert_eq!(san_of(&pos, &moves[0]), "O-O");
        let moves = find_moves(&pos, Square::E1, Square::C1);
        assert_eq!(san_of(&pos, &moves[0]), "O-O-O");
    }

    #[test]
    fn umwandlung_liefert_vier_zuege() {
        let pos = position_from_fen("8/P6k/8/8/8/8/8/K7 w - - 0 1").unwrap();
        assert_eq!(find_moves(&pos, Square::A7, Square::A8).len(), 4);
    }

    #[test]
    fn illegaler_zug_wird_nicht_gefunden() {
        let pos = Chess::default();
        assert!(find_moves(&pos, Square::E2, Square::E5).is_empty());
        assert!(find_moves(&pos, Square::E7, Square::E5).is_empty());
    }

    #[test]
    fn uci_rundlauf() {
        let pos = position_from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        let m = parse_uci(&pos, "e1g1").unwrap();
        assert_eq!(san_of(&pos, &m), "O-O");
        assert_eq!(uci_of(&m), "e1g1");
        assert!(parse_uci(&pos, "e1e3").is_none());
    }

    #[test]
    fn san_und_fen_rundlauf() {
        let pos = Chess::default();
        let m = parse_san(&pos, "e4").unwrap();
        let pos = play(&pos, &m);
        assert_eq!(
            fen_of(&pos),
            "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1"
        );
    }
}
