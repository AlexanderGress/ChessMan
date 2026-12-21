//! Eine Partie als Variantenbaum.
//!
//! Jeder Knoten ist eine Stellung nach einem Zug. Das erste Kind eines Knotens
//! ist die Hauptfortsetzung, alle weiteren Kinder sind Varianten. Ein Zug auf
//! dem Brett, der von der gespeicherten Fortsetzung abweicht, legt also
//! automatisch eine neue Variante an.

use schach_core::{Chess, Color, Move, Position, play, san_of};

/// Index eines Knotens im Baum.
pub type NodeId = usize;

/// Der Wurzelknoten (Ausgangsstellung der Partie).
pub const ROOT: NodeId = 0;

#[derive(Debug, Clone)]
pub struct Node {
    pub parent: Option<NodeId>,
    /// Zug, der zu diesem Knoten geführt hat (`None` nur an der Wurzel).
    pub mv: Option<Move>,
    /// Der Zug in SAN, z. B. `Nf3`.
    pub san: String,
    /// Stellung nach dem Zug.
    pub position: Chess,
    /// Fortsetzungen: `children[0]` ist die Hauptfortsetzung.
    pub children: Vec<NodeId>,
    /// Kommentar vor dem Zug (typisch am Anfang einer Variante).
    pub pre_comment: String,
    /// Kommentar nach dem Zug (an der Wurzel: Kommentar vor der Partie).
    pub comment: String,
    /// Bewertungssymbole als PGN-NAG-Nummern (1 = `!`, 2 = `?`, ...).
    pub nags: Vec<u8>,
    /// Gelöschte Knoten bleiben im Speicher, werden aber übersprungen.
    deleted: bool,
}

/// Eine Partie: Kopfzeilen plus Zugbaum.
#[derive(Debug, Clone)]
pub struct Game {
    /// Kopfzeilen in PGN-Reihenfolge (Event, Site, Date, Round, White, Black, Result, ...).
    pub headers: Vec<(String, String)>,
    nodes: Vec<Node>,
    current: NodeId,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

impl Game {
    /// Neue Partie aus der Grundstellung.
    pub fn new() -> Self {
        Self::from_position(Chess::default())
    }

    /// Neue Partie aus einer beliebigen Stellung.
    pub fn from_position(position: Chess) -> Self {
        let headers = ["Event", "Site", "Date", "Round", "White", "Black", "Result"]
            .iter()
            .map(|k| {
                let v = if *k == "Result" { "*" } else { "?" };
                (k.to_string(), v.to_string())
            })
            .collect();
        Self {
            headers,
            nodes: vec![Node {
                parent: None,
                mv: None,
                san: String::new(),
                position,
                children: Vec::new(),
                pre_comment: String::new(),
                comment: String::new(),
                nags: Vec::new(),
                deleted: false,
            }],
            current: ROOT,
        }
    }

    pub fn header(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn set_header(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.headers.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.headers.push((key.to_string(), value)),
        }
    }

    /// Anzahl der Knoten (inklusive gelöschter); gültige Ids sind kleiner.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id]
    }

    /// Ausgangsstellung der Partie.
    pub fn start_position(&self) -> &Chess {
        &self.nodes[ROOT].position
    }

    pub fn current(&self) -> NodeId {
        self.current
    }

    pub fn current_node(&self) -> &Node {
        &self.nodes[self.current]
    }

    pub fn current_position(&self) -> &Chess {
        &self.nodes[self.current].position
    }

    /// Fortsetzungen eines Knotens (ohne gelöschte).
    pub fn children(&self, id: NodeId) -> &[NodeId] {
        &self.nodes[id].children
    }

    /// Stellung vor dem Zug, der zu `id` geführt hat.
    pub fn position_before(&self, id: NodeId) -> &Chess {
        let parent = self.nodes[id].parent.unwrap_or(ROOT);
        &self.nodes[parent].position
    }

    /// Zug in der aktuellen Stellung spielen. Gibt es diesen Zug als Fortsetzung
    /// schon, wird nur dorthin gesprungen; sonst entsteht eine neue Fortsetzung
    /// (die Hauptfortsetzung, falls noch keine existiert, sonst eine Variante).
    /// Der Zug muss legal sein.
    pub fn play(&mut self, mv: &Move) -> NodeId {
        let parent = self.current;
        if let Some(&existing) = self.nodes[parent]
            .children
            .iter()
            .find(|&&c| self.nodes[c].mv.as_ref() == Some(mv))
        {
            self.current = existing;
            return existing;
        }
        let before = &self.nodes[parent].position;
        let node = Node {
            parent: Some(parent),
            mv: Some(*mv),
            san: san_of(before, mv),
            position: play(before, mv),
            children: Vec::new(),
            pre_comment: String::new(),
            comment: String::new(),
            nags: Vec::new(),
            deleted: false,
        };
        let id = self.nodes.len();
        self.nodes.push(node);
        self.nodes[parent].children.push(id);
        self.current = id;
        id
    }

    pub fn go_to(&mut self, id: NodeId) {
        if id < self.nodes.len() && !self.nodes[id].deleted {
            self.current = id;
        }
    }

    /// Einen Zug zurück. Gibt `false` zurück, wenn schon am Anfang.
    pub fn back(&mut self) -> bool {
        match self.nodes[self.current].parent {
            Some(p) => {
                self.current = p;
                true
            }
            None => false,
        }
    }

    /// Einen Zug vor (Hauptfortsetzung). Gibt `false` zurück, wenn schon am Ende.
    pub fn forward(&mut self) -> bool {
        match self.nodes[self.current].children.first() {
            Some(&c) => {
                self.current = c;
                true
            }
            None => false,
        }
    }

    pub fn go_start(&mut self) {
        self.current = ROOT;
    }

    /// Bis zum Ende der aktuellen Linie vorspulen.
    pub fn go_end(&mut self) {
        while self.forward() {}
    }

    /// Knoten von der Wurzel bis `id` (ohne Wurzel).
    pub fn path_to(&self, id: NodeId) -> Vec<NodeId> {
        let mut path = Vec::new();
        let mut n = id;
        while let Some(p) = self.nodes[n].parent {
            path.push(n);
            n = p;
        }
        path.reverse();
        path
    }

    /// Hauptlinie ab der Wurzel.
    pub fn mainline(&self) -> Vec<NodeId> {
        let mut line = Vec::new();
        let mut n = ROOT;
        while let Some(&c) = self.nodes[n].children.first() {
            line.push(c);
            n = c;
        }
        line
    }

    /// Ist `id` Teil einer Variante (nicht der Hauptlinie)?
    pub fn is_in_variation(&self, id: NodeId) -> bool {
        let mut n = id;
        while let Some(p) = self.nodes[n].parent {
            if self.nodes[p].children.first() != Some(&n) {
                return true;
            }
            n = p;
        }
        false
    }

    /// Variante, die `id` enthält, um eine Stufe nach vorn ziehen
    /// (bei Stufe 0 wird sie zur Hauptfortsetzung).
    pub fn promote_variation(&mut self, id: NodeId) {
        let mut n = id;
        while let Some(p) = self.nodes[n].parent {
            let siblings = &mut self.nodes[p].children;
            let idx = siblings.iter().position(|&c| c == n).expect("Kind fehlt");
            if idx > 0 {
                siblings.swap(idx, idx - 1);
                return;
            }
            n = p;
        }
    }

    /// Zug `id` samt allen Folgezügen löschen. Steht die aktuelle Stellung
    /// darin, springt sie zum Vorgänger.
    pub fn delete_from(&mut self, id: NodeId) {
        let Some(parent) = self.nodes[id].parent else {
            return;
        };
        self.nodes[parent].children.retain(|&c| c != id);
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            self.nodes[n].deleted = true;
            stack.extend(self.nodes[n].children.iter().copied());
        }
        if self.nodes[self.current].deleted {
            self.current = parent;
        }
    }

    /// Zugnummer, unter der der Zug zu `id` gespielt wurde.
    pub fn move_number(&self, id: NodeId) -> u32 {
        self.position_before(id).fullmoves().get()
    }

    /// Hat Weiß den Zug zu `id` gespielt?
    pub fn is_white_move(&self, id: NodeId) -> bool {
        self.position_before(id).turn() == Color::White
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schach_core::parse_san;

    fn spiele(game: &mut Game, zuege: &str) {
        for san in zuege.split_whitespace() {
            let m = parse_san(game.current_position(), san).unwrap_or_else(|| panic!("{san}"));
            game.play(&m);
        }
    }

    #[test]
    fn zuege_landen_in_der_hauptlinie() {
        let mut g = Game::new();
        spiele(&mut g, "e4 e5 Nf3 Nc6");
        let sans: Vec<_> = g
            .mainline()
            .iter()
            .map(|&n| g.node(n).san.clone())
            .collect();
        assert_eq!(sans, ["e4", "e5", "Nf3", "Nc6"]);
    }

    #[test]
    fn abweichender_zug_wird_variante() {
        let mut g = Game::new();
        spiele(&mut g, "e4 e5 Nf3");
        g.back();
        g.back();
        spiele(&mut g, "c5");
        assert!(g.is_in_variation(g.current()));
        assert_eq!(g.children(g.mainline()[0]).len(), 2);
        // Gleichen Zug nochmal: keine Dublette
        g.back();
        spiele(&mut g, "e5");
        assert_eq!(g.children(g.mainline()[0]).len(), 2);
        assert!(!g.is_in_variation(g.current()));
    }

    #[test]
    fn variante_hochstufen_und_loeschen() {
        let mut g = Game::new();
        spiele(&mut g, "e4 e5");
        g.back();
        spiele(&mut g, "c5");
        let c5 = g.current();
        g.promote_variation(c5);
        assert_eq!(g.mainline()[1], c5);
        g.delete_from(c5);
        assert_eq!(g.current(), g.mainline()[0]);
        assert_eq!(g.node(g.mainline()[1]).san, "e5");
    }

    #[test]
    fn zugnummern() {
        let mut g = Game::new();
        spiele(&mut g, "d4 d5 c4");
        let l = g.mainline();
        assert_eq!((g.move_number(l[0]), g.is_white_move(l[0])), (1, true));
        assert_eq!((g.move_number(l[1]), g.is_white_move(l[1])), (1, false));
        assert_eq!((g.move_number(l[2]), g.is_white_move(l[2])), (2, true));
    }
}
