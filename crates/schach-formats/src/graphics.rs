//! Grafik-Kommentare in PGN (ChessBase/Lichess-Konvention):
//! `[%cal Ge2e4,Rd8d1]` = Pfeile, `[%csl Gf3,Yc6]` = markierte Felder.
//! Farben: R(ot), G(rün), Y(gelb), B(lau).

use schach_core::Square;

/// Farbe einer Markierung.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Red,
    Green,
    Yellow,
    Blue,
}

impl Mark {
    fn from_char(c: char) -> Option<Self> {
        match c.to_ascii_uppercase() {
            'R' => Some(Self::Red),
            'G' => Some(Self::Green),
            'Y' => Some(Self::Yellow),
            'B' => Some(Self::Blue),
            _ => None,
        }
    }
}

/// Pfeile und Felder aus einem Kommentar.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Graphics {
    pub arrows: Vec<(Square, Square, Mark)>,
    pub squares: Vec<(Square, Mark)>,
}

impl Graphics {
    pub fn is_empty(&self) -> bool {
        self.arrows.is_empty() && self.squares.is_empty()
    }
}

/// Alle `[%cal …]`/`[%csl …]` eines Kommentars auswerten.
pub fn parse(comment: &str) -> Graphics {
    let mut g = Graphics::default();
    for (name, args) in commands(comment) {
        for item in args.split(',').map(str::trim) {
            let mut chars = item.chars();
            let Some(mark) = chars.next().and_then(Mark::from_char) else {
                continue;
            };
            let rest = chars.as_str();
            match name {
                "cal" if rest.len() == 4 => {
                    if let (Ok(a), Ok(b)) = (rest[..2].parse(), rest[2..].parse()) {
                        g.arrows.push((a, b, mark));
                    }
                }
                "csl" if rest.len() == 2 => {
                    if let Ok(s) = rest.parse() {
                        g.squares.push((s, mark));
                    }
                }
                _ => {}
            }
        }
    }
    g
}

/// Kommentar ohne `[%…]`-Befehle (z. B. auch `[%clk …]`, `[%eval …]`),
/// für die Anzeige.
pub fn strip(comment: &str) -> String {
    let mut out = String::with_capacity(comment.len());
    let mut rest = comment;
    while let Some(start) = rest.find("[%") {
        out.push_str(&rest[..start]);
        match rest[start..].find(']') {
            Some(end) => rest = &rest[start + end + 1..],
            None => {
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `(befehl, argumente)` aller `[%befehl argumente]` im Text.
fn commands(comment: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = comment;
    while let Some(start) = rest.find("[%") {
        let body = &rest[start + 2..];
        let Some(end) = body.find(']') else { break };
        let inner = body[..end].trim();
        let (name, args) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
        out.push((name, args.trim()));
        rest = &body[end + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_and_squares() {
        let g = parse("Idee [%cal Yd2c2,Yc3d5] und [%csl Rf1] Ende");
        assert_eq!(
            g.arrows,
            vec![
                (Square::D2, Square::C2, Mark::Yellow),
                (Square::C3, Square::D5, Mark::Yellow)
            ]
        );
        assert_eq!(g.squares, vec![(Square::F1, Mark::Red)]);
        assert_eq!(
            strip("Idee [%cal Yd2c2,Yc3d5] und [%csl Rf1] Ende"),
            "Idee und Ende"
        );
        assert_eq!(strip("[%cal Rh6c1]"), "");
        assert!(parse("normaler Text [nicht]").is_empty());
        assert!(parse("[%cal Xa1a2,Ra1]").is_empty());
    }
}
