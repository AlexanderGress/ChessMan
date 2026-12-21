//! Abfrage des Lichess-Explorers (`explorer.lichess.ovh`).
//!
//! Der Dienst verlangt einen persönlichen API-Token
//! (lichess.org → Einstellungen → API-Zugangsschlüssel, keine Rechte nötig).
//! Lichess bittet darum, nur eine Anfrage gleichzeitig zu stellen und nach
//! HTTP 429 eine Minute zu warten; das regelt der Aufrufer.

use std::time::Duration;

use schach_core::{Chess, fen_of, parse_san};
use serde::Deserialize;

use crate::{Explorer, ExplorerMove, Stats, TopGame};

/// Welche Lichess-Datenbank.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    /// Partien von Meistern (über 2200, OTB).
    Masters,
    /// Partien auf Lichess, gefiltert nach Bedenkzeit und Elo-Gruppen.
    Lichess {
        /// z. B. `["blitz", "rapid", "classical"]`
        speeds: Vec<String>,
        /// Untergrenzen der Elo-Gruppen, z. B. `[2000, 2200, 2500]`
        ratings: Vec<u32>,
    },
}

/// Seite für einen neuen Token (Beschreibung vorausgefüllt, keine Rechte).
pub const TOKEN_URL: &str = "https://lichess.org/account/oauth/token/create?description=ChessMan";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExplorerError {
    /// Kein Token eingetragen.
    NoToken,
    /// Token abgelehnt (HTTP 401/403).
    Unauthorized,
    /// Zu viele Anfragen (HTTP 429): eine Minute warten.
    RateLimited,
    Network(String),
    Parse(String),
}

impl std::fmt::Display for ExplorerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoToken => write!(f, "Für den Lichess-Explorer ist ein Token nötig."),
            Self::Unauthorized => write!(f, "Lichess hat den Token abgelehnt."),
            Self::RateLimited => write!(f, "Lichess: zu viele Anfragen, bitte eine Minute warten."),
            Self::Network(e) => write!(f, "Netzwerkfehler: {e}"),
            Self::Parse(e) => write!(f, "Antwort nicht lesbar: {e}"),
        }
    }
}

impl std::error::Error for ExplorerError {}

/// Basisadresse (für Tests über `CHESSMAN_EXPLORER_URL` änderbar).
fn base_url() -> String {
    std::env::var("CHESSMAN_EXPLORER_URL").unwrap_or_else(|_| "https://explorer.lichess.ovh".into())
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent("ChessMan (Schachprogramm)")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

/// Statistik zur Stellung `pos` abfragen (blockiert; im Hintergrund aufrufen).
pub fn fetch(source: &Source, pos: &Chess, token: &str) -> Result<Explorer, ExplorerError> {
    let token = token.trim();
    if token.is_empty() {
        return Err(ExplorerError::NoToken);
    }
    let fen = fen_of(pos);
    let agent = agent();
    let req = match source {
        Source::Masters => agent
            .get(format!("{}/masters", base_url()))
            .query("fen", &fen)
            .query("moves", "15")
            .query("topGames", "8"),
        Source::Lichess { speeds, ratings } => {
            let ratings: Vec<String> = ratings.iter().map(u32::to_string).collect();
            agent
                .get(format!("{}/lichess", base_url()))
                .query("variant", "standard")
                .query("fen", &fen)
                .query("speeds", speeds.join(","))
                .query("ratings", ratings.join(","))
                .query("moves", "15")
                .query("topGames", "4")
                .query("recentGames", "0")
        }
    };
    let resp = req
        .header("Authorization", &format!("Bearer {token}"))
        .header("Accept", "application/json")
        .call();
    let mut resp = match resp {
        Ok(r) => r,
        Err(ureq::Error::StatusCode(401 | 403)) => return Err(ExplorerError::Unauthorized),
        Err(ureq::Error::StatusCode(429)) => return Err(ExplorerError::RateLimited),
        Err(e) => return Err(ExplorerError::Network(e.to_string())),
    };
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| ExplorerError::Network(e.to_string()))?;
    parse(&text, pos)
}

#[derive(Deserialize)]
struct RawResponse {
    #[serde(default)]
    white: u64,
    #[serde(default)]
    draws: u64,
    #[serde(default)]
    black: u64,
    #[serde(default)]
    moves: Vec<RawMove>,
    #[serde(default, rename = "topGames")]
    top_games: Vec<RawGame>,
    #[serde(default)]
    opening: Option<RawOpening>,
}

#[derive(Deserialize)]
struct RawMove {
    san: String,
    #[serde(default)]
    white: u64,
    #[serde(default)]
    draws: u64,
    #[serde(default)]
    black: u64,
    #[serde(default, rename = "averageRating")]
    average_rating: Option<u32>,
}

#[derive(Deserialize)]
struct RawGame {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uci: Option<String>,
    #[serde(default)]
    winner: Option<String>,
    white: RawPlayer,
    black: RawPlayer,
    #[serde(default)]
    year: Option<u32>,
}

#[derive(Deserialize)]
struct RawPlayer {
    #[serde(default)]
    name: String,
    #[serde(default)]
    rating: Option<u32>,
}

#[derive(Deserialize)]
struct RawOpening {
    eco: String,
    name: String,
}

/// JSON-Antwort des Explorers in [`Explorer`] umwandeln.
pub fn parse(text: &str, pos: &Chess) -> Result<Explorer, ExplorerError> {
    let raw: RawResponse =
        serde_json::from_str(text).map_err(|e| ExplorerError::Parse(e.to_string()))?;
    let moves: Vec<ExplorerMove> = raw
        .moves
        .into_iter()
        .map(|m| {
            let stats = Stats {
                white: m.white,
                draws: m.draws,
                black: m.black,
            };
            ExplorerMove {
                mv: parse_san(pos, &m.san),
                games: stats.total(),
                san: m.san,
                stats,
                average_rating: m.average_rating,
            }
        })
        .collect();
    let top_games = raw
        .top_games
        .into_iter()
        .map(|g| {
            // SAN des Zuges, mit dem die Partie weiterging
            let san = g.uci.as_deref().and_then(|u| {
                moves
                    .iter()
                    .find(|m| m.mv.as_ref().is_some_and(|mv| uci_matches(mv, u)))
                    .map(|m| m.san.clone())
            });
            TopGame {
                id: g.id,
                white: g.white.name,
                white_rating: g.white.rating,
                black: g.black.name,
                black_rating: g.black.rating,
                year: g.year,
                result: match g.winner.as_deref() {
                    Some("white") => "1-0",
                    Some("black") => "0-1",
                    _ => "½-½",
                }
                .into(),
                san,
            }
        })
        .collect();
    Ok(Explorer {
        games: raw.white + raw.draws + raw.black,
        stats: Stats {
            white: raw.white,
            draws: raw.draws,
            black: raw.black,
        },
        moves,
        top_games,
        opening: raw.opening.map(|o| (o.eco, o.name)),
    })
}

/// Passt ein UCI-Text (auch Lichess-Rochade „e1h1“) zum Zug?
fn uci_matches(mv: &schach_core::Move, uci: &str) -> bool {
    use schach_core::CastlingMode;
    mv.to_uci(CastlingMode::Standard).to_string() == uci
        || mv.to_uci(CastlingMode::Chess960).to_string() == uci
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTERS: &str = r#"{"white":1212,"draws":1630,"black":1080,
      "moves":[
        {"uci":"e2e4","san":"e4","averageRating":2401,"white":500,"draws":600,"black":400,"game":null},
        {"uci":"d2d4","san":"d4","averageRating":2414,"white":450,"draws":700,"black":350,"game":null},
        {"uci":"e1h1","san":"O-O","averageRating":2300,"white":1,"draws":0,"black":0,"game":null}
      ],
      "topGames":[{"uci":"d2d4","id":"abc123","winner":"white",
        "black":{"name":"Kasparov, G.","rating":2851},
        "white":{"name":"Karpov, A.","rating":2780},"year":1990,"month":"1990-10"}],
      "opening":{"eco":"A00","name":"Start"}}"#;

    #[test]
    fn parse_masters() {
        let pos = Chess::default();
        let ex = parse(MASTERS, &pos).unwrap();
        assert_eq!(ex.stats.total(), 1212 + 1630 + 1080);
        assert_eq!(ex.moves.len(), 3);
        assert_eq!(ex.moves[0].san, "e4");
        assert_eq!(ex.moves[0].games, 1500);
        assert_eq!(ex.moves[0].average_rating, Some(2401));
        assert!(ex.moves[0].mv.is_some());
        assert!(
            ex.moves[2].mv.is_none(),
            "unmögliche Rochade bleibt ohne Zug"
        );
        assert_eq!(ex.top_games[0].white, "Karpov, A.");
        assert_eq!(ex.top_games[0].result, "1-0");
        assert_eq!(ex.top_games[0].san.as_deref(), Some("d4"));
        assert_eq!(ex.opening, Some(("A00".into(), "Start".into())));
    }

    #[test]
    fn no_token() {
        let err = fetch(&Source::Masters, &Chess::default(), " ").unwrap_err();
        assert_eq!(err, ExplorerError::NoToken);
    }

    /// Echter Server oder Mock: `CHESSMAN_EXPLORER_URL=… SCHACH_TEST_LICHESS_TOKEN=… cargo test`
    #[test]
    fn live() {
        let Ok(token) = std::env::var("SCHACH_TEST_LICHESS_TOKEN") else {
            return;
        };
        let ex = fetch(&Source::Masters, &Chess::default(), &token).unwrap();
        assert!(!ex.moves.is_empty());
        let ex = fetch(
            &Source::Lichess {
                speeds: vec!["blitz".into(), "rapid".into()],
                ratings: vec![2000, 2200],
            },
            &Chess::default(),
            &token,
        )
        .unwrap();
        assert!(!ex.moves.is_empty());
    }
}
