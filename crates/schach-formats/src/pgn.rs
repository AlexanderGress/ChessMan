//! PGN (Portable Game Notation) lesen und schreiben.

use schach_core::parse_san;
use schach_game::{Game, NodeId, ROOT};
use std::fmt::Write as _;

/// Problem beim Einlesen einer Partie. Die Partie wird trotzdem bis zur
/// Fehlerstelle übernommen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PgnWarning {
    /// Nummer der Partie in der Datei (ab 1).
    pub game: usize,
    pub message: String,
}

/// Ergebnis von [`read`].
#[derive(Debug, Default)]
pub struct PgnFile {
    pub games: Vec<Game>,
    pub warnings: Vec<PgnWarning>,
}

#[derive(Debug, Clone, PartialEq)]
enum Token<'a> {
    Header(&'a str, String),
    Comment(&'a str),
    Open,
    Close,
    Nag(u8),
    Result(&'a str),
    San(&'a str),
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn next_token(&mut self) -> Option<Token<'a>> {
        loop {
            let rest = self.rest();
            let c = rest.chars().next()?;
            let at_line_start = self.pos == 0 || self.src.as_bytes()[self.pos - 1] == b'\n';
            match c {
                c if c.is_whitespace() => self.pos += c.len_utf8(),
                '%' if at_line_start => self.skip_line(),
                ';' => self.skip_line(),
                '{' => {
                    let end = rest.find('}').unwrap_or(rest.len());
                    self.pos += (end + 1).min(rest.len());
                    return Some(Token::Comment(rest[1..end].trim()));
                }
                '[' => {
                    let end = rest.find(']').unwrap_or(rest.len());
                    self.pos += (end + 1).min(rest.len());
                    let inner = rest[1..end].trim();
                    let (key, value) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
                    let value = value.trim();
                    let value = value.strip_prefix('"').unwrap_or(value);
                    let value = value.strip_suffix('"').unwrap_or(value);
                    return Some(Token::Header(
                        key,
                        value.replace("\\\"", "\"").replace("\\\\", "\\"),
                    ));
                }
                '(' => {
                    self.pos += 1;
                    return Some(Token::Open);
                }
                ')' => {
                    self.pos += 1;
                    return Some(Token::Close);
                }
                '$' => {
                    let len = rest[1..]
                        .find(|c: char| !c.is_ascii_digit())
                        .unwrap_or(rest.len() - 1);
                    self.pos += 1 + len;
                    if let Ok(n) = rest[1..1 + len].parse() {
                        return Some(Token::Nag(n));
                    }
                }
                _ => {
                    let len = rest
                        .find(|c: char| c.is_whitespace() || "{}()[];$".contains(c))
                        .unwrap_or(rest.len())
                        .max(c.len_utf8());
                    self.pos += len;
                    let word = &rest[..len];
                    match word {
                        "1-0" | "0-1" | "1/2-1/2" | "*" => return Some(Token::Result(word)),
                        _ => {}
                    }
                    // Zugnummern wie "12." oder "12..." überspringen, auch "12.e4"
                    let san = word.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
                    if !san.is_empty() {
                        return Some(Token::San(san));
                    }
                }
            }
        }
    }

    fn skip_line(&mut self) {
        self.pos += self.rest().find('\n').unwrap_or(self.rest().len());
    }
}

/// Bewertungszeichen am Zugende (`!`, `?!`, ...) abtrennen und als NAG liefern.
fn split_suffix(san: &str) -> (&str, Option<u8>) {
    let core = san.trim_end_matches(['!', '?']);
    let nag = match &san[core.len()..] {
        "!" => Some(1),
        "?" => Some(2),
        "!!" => Some(3),
        "??" => Some(4),
        "!?" => Some(5),
        "?!" => Some(6),
        _ => None,
    };
    (core, nag)
}

/// Alle Partien eines PGN-Textes lesen.
pub fn read(text: &str) -> PgnFile {
    let mut file = PgnFile::default();
    let mut lexer = Lexer { src: text, pos: 0 };
    let mut builder: Option<Builder> = None;

    while let Some(tok) = lexer.next_token() {
        if let Token::Header(..) = tok
            && builder.as_ref().is_some_and(|b| b.has_moves)
        {
            file.finish(builder.take());
        }
        let b = builder.get_or_insert_with(|| Builder::new(file.games.len() + 1));
        if let Token::Result(r) = tok {
            if b.stack.is_empty() {
                b.game.set_header("Result", r);
                file.finish(builder.take());
            }
            continue;
        }
        b.feed(tok, &mut file.warnings);
    }
    file.finish(builder.take());
    file
}

impl PgnFile {
    fn finish(&mut self, builder: Option<Builder>) {
        if let Some(mut b) = builder
            && (b.has_moves || b.has_headers)
        {
            b.game.go_start();
            self.games.push(b.game);
        }
    }
}

struct Builder {
    number: usize,
    game: Game,
    /// Knoten, an dem der nächste Zug angehängt wird.
    cur: NodeId,
    /// Zuletzt gespielter Zug (Ziel von NAGs und Kommentaren).
    last: Option<NodeId>,
    /// Für jede offene Klammer: (cur, last) vor der Variante.
    stack: Vec<(NodeId, Option<NodeId>)>,
    pending_comment: String,
    /// Nach einem Fehler: Rest der Partie ignorieren.
    broken: bool,
    has_moves: bool,
    has_headers: bool,
}

impl Builder {
    fn new(number: usize) -> Self {
        Self {
            number,
            game: Game::new(),
            cur: ROOT,
            last: None,
            stack: Vec::new(),
            pending_comment: String::new(),
            broken: false,
            has_moves: false,
            has_headers: false,
        }
    }

    fn feed(&mut self, tok: Token<'_>, warnings: &mut Vec<PgnWarning>) {
        match tok {
            Token::Header(key, value) => {
                self.has_headers = true;
                if key == "FEN" {
                    match schach_core::position_from_fen(&value) {
                        Ok(pos) if !self.has_moves => {
                            let headers = std::mem::take(&mut self.game.headers);
                            self.game = Game::from_position(pos);
                            self.game.headers = headers;
                        }
                        Ok(_) => {}
                        Err(e) => self.warn(warnings, e.to_string()),
                    }
                }
                self.game.set_header(key, value);
            }
            _ if self.broken => {}
            Token::Comment(c) => {
                let target = match self.last {
                    Some(n) => &mut self.game.node_mut(n).comment,
                    None if self.cur == ROOT && self.stack.is_empty() => {
                        &mut self.game.node_mut(ROOT).comment
                    }
                    None => &mut self.pending_comment,
                };
                append(target, c);
            }
            Token::Nag(n) => {
                if let Some(last) = self.last {
                    self.game.node_mut(last).nags.push(n);
                }
            }
            Token::Open => match self.last {
                Some(last) => {
                    self.stack.push((self.cur, self.last));
                    self.cur = self.game.node(last).parent.unwrap_or(ROOT);
                    self.last = None;
                }
                None => self.warn(warnings, "Variante ohne vorherigen Zug".into()),
            },
            Token::Close => match self.stack.pop() {
                Some((cur, last)) => {
                    self.cur = cur;
                    self.last = last;
                }
                None => self.warn(warnings, "Schließende Klammer ohne öffnende".into()),
            },
            Token::San(word) => {
                let (san, nag) = split_suffix(word);
                // Manche Programme schreiben "0-0" statt "O-O"; "Z0" o. ä. sind Nullzüge
                let san = san.replace('0', "O");
                let pos = self.game.node(self.cur).position.clone();
                match parse_san(&pos, &san) {
                    Some(m) => {
                        self.game.go_to(self.cur);
                        let id = self.game.play(&m);
                        if !self.pending_comment.is_empty() {
                            self.game.node_mut(id).pre_comment =
                                std::mem::take(&mut self.pending_comment);
                        }
                        if let Some(nag) = nag {
                            self.game.node_mut(id).nags.push(nag);
                        }
                        self.cur = id;
                        self.last = Some(id);
                        self.has_moves = true;
                    }
                    None => {
                        self.warn(
                            warnings,
                            format!("Ungültiger Zug „{word}“, Rest der Partie übersprungen"),
                        );
                        self.broken = true;
                    }
                }
            }
            Token::Result(_) => {}
        }
    }

    fn warn(&self, warnings: &mut Vec<PgnWarning>, message: String) {
        warnings.push(PgnWarning {
            game: self.number,
            message,
        });
    }
}

fn append(target: &mut String, c: &str) {
    if !target.is_empty() {
        target.push(' ');
    }
    target.push_str(c);
}

/// Eine Partie als PGN schreiben.
pub fn write(game: &Game) -> String {
    let mut out = String::new();
    for (k, v) in &game.headers {
        let v = v.replace('\\', "\\\\").replace('"', "\\\"");
        let _ = writeln!(out, "[{k} \"{v}\"]");
    }
    if game.start_position() != &schach_core::Chess::default() && game.header("FEN").is_none() {
        let _ = writeln!(out, "[SetUp \"1\"]");
        let _ = writeln!(
            out,
            "[FEN \"{}\"]",
            schach_core::fen_of(game.start_position())
        );
    }
    out.push('\n');

    let mut tokens = Vec::new();
    let root_comment = &game.node(ROOT).comment;
    if !root_comment.is_empty() {
        tokens.push(format!("{{{root_comment}}}"));
    }
    write_line(game, ROOT, true, &mut tokens);
    tokens.push(game.header("Result").unwrap_or("*").to_string());

    // Zeilen auf höchstens 80 Zeichen umbrechen
    let mut line = String::new();
    for tok in tokens {
        if !line.is_empty() && line.len() + 1 + tok.len() > 80 {
            out.push_str(&line);
            out.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&tok);
    }
    out.push_str(&line);
    out.push_str("\n\n");
    out
}

/// Mehrere Partien als eine PGN-Datei schreiben.
pub fn write_all<'a>(games: impl IntoIterator<Item = &'a Game>) -> String {
    games.into_iter().map(write).collect()
}

/// Fortsetzung ab `from` schreiben: Hauptzug, dann dessen Varianten in Klammern.
fn write_line(game: &Game, from: NodeId, mut force_number: bool, tokens: &mut Vec<String>) {
    let mut node = from;
    while let Some(&main) = game.children(node).first() {
        force_number = write_move(game, main, force_number, tokens);
        for &var in &game.children(node)[1..] {
            tokens.push("(".into());
            let force = write_move(game, var, true, tokens);
            write_line(game, var, force, tokens);
            // "(" und ")" direkt an die Züge kleben
            let close = tokens.pop().map(|t| t + ")");
            tokens.extend(close);
            force_number = true;
        }
        node = main;
    }
}

/// Schreibt einen Zug mit Nummer, NAGs und Kommentaren. Gibt zurück, ob der
/// nächste Zug eine eigene Nummer braucht.
fn write_move(game: &Game, id: NodeId, force_number: bool, tokens: &mut Vec<String>) -> bool {
    let node = game.node(id);
    let open = tokens.last().is_some_and(|t| t == "(");
    if open {
        tokens.pop();
    }
    let mut prefix = if open { "(".to_string() } else { String::new() };
    if !node.pre_comment.is_empty() {
        tokens.push(format!("{prefix}{{{}}}", node.pre_comment));
        prefix.clear();
    }
    let number = game.move_number(id);
    let text = if game.is_white_move(id) {
        format!("{prefix}{number}. {}", node.san)
    } else if force_number || !node.pre_comment.is_empty() {
        format!("{prefix}{number}... {}", node.san)
    } else {
        format!("{prefix}{}", node.san)
    };
    tokens.push(text);
    for nag in &node.nags {
        tokens.push(format!("${nag}"));
    }
    if !node.comment.is_empty() {
        tokens.push(format!("{{{}}}", node.comment));
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEISPIEL: &str = r#"[Event "Test"]
[White "Schottisch"]
[Black "Seltene 3.Züge"]
[Result "*"]

{Vorwort} 1. e4 e5 2. Nf3 Nc6 3. d4 d6 (3... Nxd4 4. Nxd4 exd4 5.
Qxd4 {-> siehe Schottisch}) (3... Nf6 4. d5 (4. dxe5 Nxe4 5. Bc4 {ist auch möglich.}) 4... Ne7 $14) 4. dxe5!? *

[Event "Zweite"]

1. d4 d5 2. c4 1-0
"#;

    #[test]
    fn liest_varianten_kommentare_und_nags() {
        let file = read(BEISPIEL);
        assert!(file.warnings.is_empty(), "{:?}", file.warnings);
        assert_eq!(file.games.len(), 2);
        let g = &file.games[0];
        assert_eq!(g.header("Black"), Some("Seltene 3.Züge"));
        assert_eq!(g.node(ROOT).comment, "Vorwort");
        let main: Vec<_> = g
            .mainline()
            .iter()
            .map(|&n| g.node(n).san.as_str())
            .collect();
        assert_eq!(main, ["e4", "e5", "Nf3", "Nc6", "d4", "d6", "dxe5"]);
        let d4 = g.mainline()[4];
        assert_eq!(g.children(d4).len(), 3);
        let dxe5 = g.mainline()[6];
        assert_eq!(g.node(dxe5).nags, [5]);
        assert_eq!(file.games[1].header("Result"), Some("1-0"));
    }

    #[test]
    fn schreiben_und_wieder_lesen_ergibt_dasselbe() {
        let file = read(BEISPIEL);
        let text = write(&file.games[0]);
        let flat = text.replace('\n', " ");
        assert!(flat.contains("3. d4 d6 (3... Nxd4 4. Nxd4"), "{text}");
        assert!(
            flat.contains("(4. dxe5 Nxe4 5. Bc4 {ist auch möglich.}) 4... Ne7 $14"),
            "{flat}"
        );
        let again = read(&text);
        assert!(again.warnings.is_empty());
        assert_eq!(write(&again.games[0]), text);
    }

    #[test]
    fn ungueltiger_zug_gibt_warnung() {
        let file = read("1. e4 e5 2. Ke3 Nc6 *");
        assert_eq!(file.games.len(), 1);
        assert_eq!(file.warnings.len(), 1);
        assert_eq!(file.games[0].mainline().len(), 2);
    }
}
