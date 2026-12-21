//! Dateiformate für Partien und Datenbanken.
//!
//! - [`pgn`]: PGN lesen und schreiben (mit Varianten, Kommentaren, NAGs)
//! - [`graphics`]: Pfeile/Felder aus Kommentaren (`[%cal]`, `[%csl]`)
//! - ChessBase-Import: eigenes Crate `schach-chessbase`

pub mod graphics;
pub mod pgn;
pub mod text;
