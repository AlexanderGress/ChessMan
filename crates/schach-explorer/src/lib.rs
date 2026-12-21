//! Eröffnungsstatistik („Opening Explorer“).
//!
//! Zwei Quellen:
//! - [`lichess`]: der öffentliche Explorer von Lichess (Datenbanken der
//!   Meisterpartien und der Lichess-Partien; die Daten stehen unter CC0).
//!   Seit 2026 verlangt der Dienst einen persönlichen API-Token (ohne
//!   besondere Rechte), den man auf lichess.org kostenlos erzeugt.
//! - [`LocalIndex`]: Statistik aus eigenen Partien (z. B. der geöffneten
//!   Datenbank), inklusive aller Varianten – ohne Internet.

pub mod lichess;

use std::collections::HashMap;

use schach_core::{Chess, Move, fen_of};
use schach_game::{Game, NodeId, ROOT};

/// Ergebniszähler (aus Sicht von Weiß).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub white: u64,
    pub draws: u64,
    pub black: u64,
}

impl Stats {
    pub fn total(&self) -> u64 {
        self.white + self.draws + self.black
    }

    /// Anteile Weiß/Remis/Schwarz in Prozent (0, 0, 0 ohne Partien).
    pub fn percent(&self) -> (f32, f32, f32) {
        let t = self.total() as f32;
        if t == 0.0 {
            return (0.0, 0.0, 0.0);
        }
        (
            100.0 * self.white as f32 / t,
            100.0 * self.draws as f32 / t,
            100.0 * self.black as f32 / t,
        )
    }

    fn add_result(&mut self, result: &str) {
        match result {
            "1-0" => self.white += 1,
            "0-1" => self.black += 1,
            "1/2-1/2" => self.draws += 1,
            _ => {}
        }
    }
}

/// Ein Zug in der Statistik.
#[derive(Debug, Clone, PartialEq)]
pub struct ExplorerMove {
    pub san: String,
    /// Der Zug in der abgefragten Stellung (falls er sich auflösen ließ).
    pub mv: Option<Move>,
    /// Wie oft der Zug vorkommt (bei eigenen Datenbanken: Partien, in deren
    /// Haupt- oder Nebenvarianten er steht).
    pub games: u64,
    pub stats: Stats,
    /// Durchschnittliche Elo der Spieler (nur Lichess).
    pub average_rating: Option<u32>,
}

/// Eine bekannte Partie aus der Stellung (z. B. Meisterpartie).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopGame {
    pub id: String,
    pub white: String,
    pub white_rating: Option<u32>,
    pub black: String,
    pub black_rating: Option<u32>,
    pub year: Option<u32>,
    /// "1-0", "0-1" oder "½-½".
    pub result: String,
    /// Zug, mit dem die Partie die Stellung verlassen hat.
    pub san: Option<String>,
}

/// Statistik zu einer Stellung.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Explorer {
    /// Anzahl Partien mit dieser Stellung (auch ohne Ergebnis).
    pub games: u64,
    /// Ergebnisse dieser Partien (nur Partien mit Ergebnis).
    pub stats: Stats,
    pub moves: Vec<ExplorerMove>,
    pub top_games: Vec<TopGame>,
    /// ECO-Code und Name der Eröffnung (nur Lichess).
    pub opening: Option<(String, String)>,
}

/// Schlüssel einer Stellung: FEN ohne Zugzähler (Stellung, Zugrecht,
/// Rochaderechte, en passant).
pub fn position_key(pos: &Chess) -> String {
    let fen = fen_of(pos);
    fen.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
}

/// Index über eigene Partien: für jede Stellung die gespielten Züge.
#[derive(Debug, Default)]
pub struct LocalIndex {
    positions: HashMap<String, PositionEntry>,
    games: usize,
}

#[derive(Debug, Default)]
struct PositionEntry {
    games: u64,
    stats: Stats,
    /// Zug (SAN) → (Anzahl Partien, Ergebnisse, Zug, Reihenfolge des ersten Auftretens)
    moves: HashMap<String, (u64, Stats, Option<Move>, usize)>,
}

impl LocalIndex {
    /// Alle Stellungen aller Partien (mit Varianten) erfassen. Jede Partie
    /// zählt pro Stellung und Zug höchstens einmal.
    pub fn build(games: &[Game]) -> Self {
        let mut index = Self {
            games: games.len(),
            ..Self::default()
        };
        for game in games {
            let result = game.header("Result").unwrap_or("*").to_string();
            let mut seen_pos = std::collections::HashSet::new();
            let mut seen_move = std::collections::HashSet::new();
            let mut stack: Vec<NodeId> = vec![ROOT];
            while let Some(id) = stack.pop() {
                let node = game.node(id);
                let key = position_key(&node.position);
                let entry = index.positions.entry(key.clone()).or_default();
                if seen_pos.insert(key.clone()) {
                    entry.games += 1;
                    entry.stats.add_result(&result);
                }
                for &child in game.children(id) {
                    let c = game.node(child);
                    if seen_move.insert((key.clone(), c.san.clone())) {
                        let order = entry.moves.len();
                        let e = entry.moves.entry(c.san.clone()).or_insert((
                            0,
                            Stats::default(),
                            c.mv,
                            order,
                        ));
                        e.0 += 1;
                        e.1.add_result(&result);
                    }
                    stack.push(child);
                }
            }
        }
        index
    }

    /// Anzahl erfasster Partien.
    pub fn game_count(&self) -> usize {
        self.games
    }

    /// Statistik zur Stellung `pos`.
    pub fn query(&self, pos: &Chess) -> Explorer {
        let Some(entry) = self.positions.get(&position_key(pos)) else {
            return Explorer::default();
        };
        let mut moves: Vec<_> = entry
            .moves
            .iter()
            .map(|(san, (n, stats, mv, order))| {
                (
                    *order,
                    ExplorerMove {
                        san: san.clone(),
                        mv: *mv,
                        games: *n,
                        stats: *stats,
                        average_rating: None,
                    },
                )
            })
            .collect();
        moves.sort_by(|a, b| b.1.games.cmp(&a.1.games).then(a.0.cmp(&b.0)));
        Explorer {
            games: entry.games,
            stats: entry.stats,
            moves: moves.into_iter().map(|(_, m)| m).collect(),
            top_games: Vec::new(),
            opening: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schach_core::parse_san;

    fn game(moves: &[&str], result: &str) -> Game {
        let mut g = Game::new();
        for san in moves {
            let m = parse_san(g.current_position(), san).unwrap();
            g.play(&m);
        }
        g.set_header("Result", result);
        g
    }

    #[test]
    fn local_index_counts_games_and_variations() {
        let mut g1 = game(&["e4", "e5", "Nf3"], "1-0");
        // Variante 1... c5 in der ersten Partie
        g1.go_to(g1.mainline()[0]);
        let m = parse_san(g1.current_position(), "c5").unwrap();
        g1.play(&m);
        let g2 = game(&["e4", "c5"], "0-1");
        let g3 = game(&["d4"], "1/2-1/2");
        let idx = LocalIndex::build(&[g1, g2, g3]);
        assert_eq!(idx.game_count(), 3);

        let start = Chess::default();
        let ex = idx.query(&start);
        assert_eq!(ex.stats.total(), 3);
        assert_eq!(ex.games, 3);
        assert_eq!(ex.moves[0].san, "e4");
        assert_eq!(ex.moves[0].games, 2);
        assert_eq!(
            ex.moves[0].stats,
            Stats {
                white: 1,
                draws: 0,
                black: 1
            }
        );
        assert_eq!(ex.moves[1].san, "d4");

        let after_e4 = schach_core::play(&start, &parse_san(&start, "e4").unwrap());
        let ex = idx.query(&after_e4);
        assert_eq!(
            ex.moves[0].san, "c5",
            "c5 in zwei Partien (einmal als Variante)"
        );
        assert_eq!(ex.moves[0].games, 2);
        assert_eq!(ex.moves[1].san, "e5");
        assert!(ex.moves[0].mv.is_some());

        let unknown = schach_core::position_from_fen("8/8/8/8/8/8/8/K6k w - - 0 1").unwrap();
        assert!(idx.query(&unknown).moves.is_empty());
    }

    #[test]
    fn percent() {
        let s = Stats {
            white: 2,
            draws: 1,
            black: 1,
        };
        assert_eq!(s.percent(), (50.0, 25.0, 25.0));
        assert_eq!(Stats::default().percent(), (0.0, 0.0, 0.0));
    }
}
