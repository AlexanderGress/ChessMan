//! Ausgabezeilen einer UCI-Engine zerlegen.

/// Bewertung aus Sicht der Seite am Zug.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Score {
    /// Centibauern (100 = ein Bauer).
    Cp(i32),
    /// Matt in n Zügen (negativ: man wird mattgesetzt).
    Mate(i32),
}

impl Score {
    /// Bewertung aus Sicht der anderen Seite.
    pub fn negate(self) -> Score {
        match self {
            Score::Cp(c) => Score::Cp(-c),
            Score::Mate(m) => Score::Mate(-m),
        }
    }

    /// Kurzform wie in Schachprogrammen üblich: `+0.35`, `-1.20`, `#5`, `#-3`.
    pub fn display(self) -> String {
        match self {
            Score::Cp(c) => format!("{:+.2}", f64::from(c) / 100.0),
            Score::Mate(m) => format!("#{m}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScoreBound {
    #[default]
    Exact,
    Lower,
    Upper,
}

/// Eine `info`-Zeile mit Analyse.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InfoLine {
    pub multipv: u32,
    pub depth: Option<u32>,
    pub seldepth: Option<u32>,
    pub score: Option<Score>,
    pub bound: ScoreBound,
    /// Gewinn/Remis/Verlust in Promille (bei `UCI_ShowWDL` bzw. Lc0).
    pub wdl: Option<(u32, u32, u32)>,
    pub nodes: Option<u64>,
    pub nps: Option<u64>,
    pub time_ms: Option<u64>,
    pub hashfull: Option<u32>,
    pub pv: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionKind {
    Check {
        default: bool,
    },
    Spin {
        default: i64,
        min: i64,
        max: i64,
    },
    Combo {
        default: String,
        choices: Vec<String>,
    },
    Button,
    String {
        default: String,
    },
}

/// Einstellbare Option einer Engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineOption {
    pub name: String,
    pub kind: OptionKind,
}

impl EngineOption {
    /// Standardwert als Text (leer bei `Button`).
    pub fn default_value(&self) -> String {
        match &self.kind {
            OptionKind::Check { default } => default.to_string(),
            OptionKind::Spin { default, .. } => default.to_string(),
            OptionKind::Combo { default, .. } | OptionKind::String { default } => default.clone(),
            OptionKind::Button => String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EngineEvent {
    Id {
        name: Option<String>,
        author: Option<String>,
    },
    Option(EngineOption),
    UciOk,
    ReadyOk,
    Info(InfoLine),
    /// `info string ...`: Mitteilung der Engine im Klartext.
    Message(String),
    BestMove {
        best: String,
        ponder: Option<String>,
    },
    /// Der Engine-Prozess hat sich beendet.
    Terminated,
}

/// Eine Zeile der Engine-Ausgabe auswerten. Unbekanntes ergibt `None`.
pub fn parse_line(line: &str) -> Option<EngineEvent> {
    let line = line.trim();
    let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    match cmd {
        "uciok" => Some(EngineEvent::UciOk),
        "readyok" => Some(EngineEvent::ReadyOk),
        "id" => {
            let (key, value) = rest.split_once(char::is_whitespace)?;
            let value = Some(value.trim().to_string());
            match key {
                "name" => Some(EngineEvent::Id {
                    name: value,
                    author: None,
                }),
                "author" => Some(EngineEvent::Id {
                    name: None,
                    author: value,
                }),
                _ => None,
            }
        }
        "bestmove" => {
            let mut it = rest.split_whitespace();
            let best = it.next()?.to_string();
            let ponder = match (it.next(), it.next()) {
                (Some("ponder"), Some(p)) => Some(p.to_string()),
                _ => None,
            };
            Some(EngineEvent::BestMove { best, ponder })
        }
        "option" => parse_option(rest).map(EngineEvent::Option),
        "info" => {
            if let Some(msg) = rest.strip_prefix("string") {
                return Some(EngineEvent::Message(msg.trim().to_string()));
            }
            parse_info(rest).map(EngineEvent::Info)
        }
        _ => None,
    }
}

fn parse_info(rest: &str) -> Option<InfoLine> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut info = InfoLine {
        multipv: 1,
        ..Default::default()
    };
    let mut i = 0;
    let num = |i: usize| tokens.get(i + 1).and_then(|t| t.parse::<u64>().ok());
    while i < tokens.len() {
        match tokens[i] {
            "depth" => info.depth = num(i).map(|n| n as u32),
            "seldepth" => info.seldepth = num(i).map(|n| n as u32),
            "multipv" => info.multipv = num(i).map_or(1, |n| n as u32),
            "nodes" => info.nodes = num(i),
            "nps" => info.nps = num(i),
            "time" => info.time_ms = num(i),
            "hashfull" => info.hashfull = num(i).map(|n| n as u32),
            "score" => {
                let kind = tokens.get(i + 1).copied();
                let value = tokens.get(i + 2).and_then(|t| t.parse::<i32>().ok());
                info.score = match (kind, value) {
                    (Some("cp"), Some(v)) => Some(Score::Cp(v)),
                    (Some("mate"), Some(v)) => Some(Score::Mate(v)),
                    _ => None,
                };
                i += 2;
                match tokens.get(i + 1) {
                    Some(&"lowerbound") => {
                        info.bound = ScoreBound::Lower;
                        i += 1;
                    }
                    Some(&"upperbound") => {
                        info.bound = ScoreBound::Upper;
                        i += 1;
                    }
                    _ => {}
                }
                i += 1;
                continue;
            }
            "wdl" => {
                let w = |k: usize| tokens.get(i + k).and_then(|t| t.parse::<u32>().ok());
                if let (Some(a), Some(b), Some(c)) = (w(1), w(2), w(3)) {
                    info.wdl = Some((a, b, c));
                }
                i += 4;
                continue;
            }
            "pv" => {
                info.pv = tokens[i + 1..].iter().map(|s| s.to_string()).collect();
                break;
            }
            // Nicht ausgewertete Schlüssel mit einem Wert
            "currmove" | "currmovenumber" | "tbhits" | "sbhits" | "cpuload" | "movesleft" => {
                i += 2;
                continue;
            }
            _ => {}
        }
        i += 2;
    }
    // Zeilen ohne Bewertung und ohne Variante (z. B. nur currmove) interessieren nicht
    (info.score.is_some() || !info.pv.is_empty()).then_some(info)
}

fn parse_option(rest: &str) -> Option<EngineOption> {
    // option name <Name mit Leerzeichen> type <t> [default <x>] [min <a>] [max <b>] [var <v>]*
    let rest = rest.strip_prefix("name")?.trim_start();
    let type_pos = find_keyword(rest, "type")?;
    let name = rest[..type_pos].trim().to_string();
    let after = &rest[type_pos + 4..];
    let mut words = after.split_whitespace();
    let kind_word = words.next()?;
    let tail: Vec<&str> = words.collect();
    let tail = tail.join(" ");

    let field = |key: &str| -> Option<String> {
        let pos = find_keyword(&tail, key)?;
        let after = &tail[pos + key.len()..];
        let end = ["default", "min", "max", "var"]
            .iter()
            .filter_map(|k| find_keyword(after, k))
            .min()
            .unwrap_or(after.len());
        Some(after[..end].trim().to_string())
    };
    let kind = match kind_word {
        "check" => OptionKind::Check {
            default: field("default").as_deref() == Some("true"),
        },
        "spin" => OptionKind::Spin {
            default: field("default")?.parse().ok()?,
            min: field("min")
                .and_then(|v| v.parse().ok())
                .unwrap_or(i64::MIN),
            max: field("max")
                .and_then(|v| v.parse().ok())
                .unwrap_or(i64::MAX),
        },
        "combo" => {
            let mut choices = Vec::new();
            let mut s = tail.as_str();
            while let Some(p) = find_keyword(s, "var") {
                s = &s[p + 3..];
                let end = find_keyword(s, "var").unwrap_or(s.len());
                let end = find_keyword(&s[..end], "default").unwrap_or(end);
                choices.push(s[..end].trim().to_string());
            }
            OptionKind::Combo {
                default: field("default").unwrap_or_default(),
                choices,
            }
        }
        "button" => OptionKind::Button,
        "string" => {
            let d = field("default").unwrap_or_default();
            OptionKind::String {
                default: if d == "<empty>" { String::new() } else { d },
            }
        }
        _ => return None,
    };
    Some(EngineOption { name, kind })
}

/// Position eines Schlüsselworts als ganzes Wort.
fn find_keyword(s: &str, key: &str) -> Option<usize> {
    let mut start = 0;
    while let Some(p) = s[start..].find(key) {
        let p = start + p;
        let before_ok = p == 0 || s.as_bytes()[p - 1].is_ascii_whitespace();
        let end = p + key.len();
        let after_ok = end == s.len() || s.as_bytes()[end].is_ascii_whitespace();
        if before_ok && after_ok {
            return Some(p);
        }
        start = p + key.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_mit_bewertung_und_variante() {
        let ev = parse_line("info depth 20 seldepth 28 multipv 2 score cp -35 upperbound nodes 123456 nps 999 hashfull 12 tbhits 0 time 456 pv e7e5 g1f3 b8c6").unwrap();
        let EngineEvent::Info(i) = ev else { panic!() };
        assert_eq!(i.depth, Some(20));
        assert_eq!(i.multipv, 2);
        assert_eq!(i.score, Some(Score::Cp(-35)));
        assert_eq!(i.bound, ScoreBound::Upper);
        assert_eq!(i.nodes, Some(123456));
        assert_eq!(i.time_ms, Some(456));
        assert_eq!(i.pv, ["e7e5", "g1f3", "b8c6"]);
    }

    #[test]
    fn matt_und_wdl() {
        let EngineEvent::Info(i) =
            parse_line("info depth 9 score mate -3 wdl 0 10 990 pv h7h6").unwrap()
        else {
            panic!()
        };
        assert_eq!(i.score, Some(Score::Mate(-3)));
        assert_eq!(i.wdl, Some((0, 10, 990)));
        assert_eq!(Score::Mate(-3).display(), "#-3");
        assert_eq!(Score::Cp(35).display(), "+0.35");
    }

    #[test]
    fn optionen() {
        let o = |l| match parse_line(l) {
            Some(EngineEvent::Option(o)) => o,
            x => panic!("{x:?}"),
        };
        assert_eq!(
            o("option name Hash type spin default 16 min 1 max 33554432"),
            EngineOption {
                name: "Hash".into(),
                kind: OptionKind::Spin {
                    default: 16,
                    min: 1,
                    max: 33554432
                }
            }
        );
        assert_eq!(
            o("option name Debug Log File type string default ").kind,
            OptionKind::String {
                default: String::new()
            }
        );
        assert_eq!(
            o("option name SyzygyPath type string default <empty>").kind,
            OptionKind::String {
                default: String::new()
            }
        );
        assert_eq!(o("option name Clear Hash type button").name, "Clear Hash");
        assert_eq!(o("option name Backend type combo default cuda-auto var cuda-auto var cuda-fp16 var onnx-dml").kind,
            OptionKind::Combo { default: "cuda-auto".into(), choices: vec!["cuda-auto".into(), "cuda-fp16".into(), "onnx-dml".into()] });
        assert_eq!(
            o("option name Ponder type check default false").kind,
            OptionKind::Check { default: false }
        );
    }

    #[test]
    fn bestmove_und_id() {
        assert_eq!(
            parse_line("bestmove e2e4 ponder e7e5"),
            Some(EngineEvent::BestMove {
                best: "e2e4".into(),
                ponder: Some("e7e5".into())
            })
        );
        assert_eq!(
            parse_line("id name Stockfish 17"),
            Some(EngineEvent::Id {
                name: Some("Stockfish 17".into()),
                author: None
            })
        );
        assert_eq!(
            parse_line("info string NNUE evaluation enabled"),
            Some(EngineEvent::Message("NNUE evaluation enabled".into()))
        );
        assert_eq!(
            parse_line("info depth 5 currmove e2e4 currmovenumber 1"),
            None
        );
    }
}
