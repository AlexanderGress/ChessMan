//! Schachengines über das UCI-Protokoll steuern.
//!
//! Die Engine läuft als eigener Prozess. Ein Lesethread nimmt ihre Ausgabe
//! entgegen und schickt sie als [`EngineEvent`] über einen Kanal; die
//! Oberfläche holt sie mit [`Engine::poll`] ab. CPU-Engines (Stockfish) und
//! GPU-Engines (Lc0) unterscheiden sich hier nicht: beide sprechen UCI.

pub mod uci;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub use uci::{EngineEvent, EngineOption, InfoLine, OptionKind, Score, ScoreBound};

/// Wie lange auf `uciok` gewartet wird.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);

/// Fehler beim Starten oder Ansprechen einer Engine.
#[derive(Debug)]
pub enum EngineError {
    Start(std::io::Error),
    NoUci(String),
    Io(std::io::Error),
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EngineError::Start(e) => write!(f, "Engine konnte nicht gestartet werden: {e}"),
            EngineError::NoUci(m) => write!(f, "Programm antwortet nicht als UCI-Engine: {m}"),
            EngineError::Io(e) => write!(f, "Verbindung zur Engine unterbrochen: {e}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// Eine laufende UCI-Engine.
pub struct Engine {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<EngineEvent>,
    /// Name laut `id name`.
    pub name: String,
    pub author: String,
    /// Einstellbare Optionen laut `option name ...`.
    pub options: Vec<EngineOption>,
    searching: bool,
    /// Anzahl gesendeter `stop`, deren `bestmove` noch aussteht. Solange das
    /// mehr als null ist, gehören eintreffende Analysezeilen zur alten Stellung.
    pending_stops: u32,
}

impl Engine {
    /// Engine starten und den UCI-Handshake abwarten. `notify` wird aus dem
    /// Lesethread bei jeder neuen Ausgabe aufgerufen (z. B. Neuzeichnen anstoßen).
    pub fn start(path: &Path, notify: impl Fn() + Send + 'static) -> Result<Self, EngineError> {
        let mut cmd = Command::new(path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // Viele Engines (Lc0) suchen Netze und Konfiguration im eigenen Ordner.
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = cmd.spawn().map_err(EngineError::Start)?;
        let stdin = child.stdin.take().expect("stdin ist gepiped");
        let stdout = child.stdout.take().expect("stdout ist gepiped");

        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("uci-reader".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if let Some(ev) = uci::parse_line(&line)
                        && tx.send(ev).is_err()
                    {
                        return;
                    }
                    notify();
                }
                let _ = tx.send(EngineEvent::Terminated);
                notify();
            })
            .map_err(EngineError::Start)?;

        let mut engine = Engine {
            child,
            stdin,
            rx,
            name: path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            author: String::new(),
            options: Vec::new(),
            searching: false,
            pending_stops: 0,
        };
        engine.send("uci")?;
        let deadline = Instant::now() + HANDSHAKE_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match engine.rx.recv_timeout(left) {
                Ok(EngineEvent::Id { name, author }) => {
                    if let Some(n) = name {
                        engine.name = n;
                    }
                    if let Some(a) = author {
                        engine.author = a;
                    }
                }
                Ok(EngineEvent::Option(o)) => engine.options.push(o),
                Ok(EngineEvent::UciOk) => break,
                Ok(EngineEvent::Terminated) => {
                    return Err(EngineError::NoUci("Programm hat sich beendet".into()));
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    let _ = engine.child.kill();
                    return Err(EngineError::NoUci("keine Antwort auf „uci“".into()));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(EngineError::NoUci("Ausgabe geschlossen".into()));
                }
            }
        }
        Ok(engine)
    }

    /// Einen Befehl an die Engine schicken.
    pub fn send(&mut self, cmd: &str) -> Result<(), EngineError> {
        writeln!(self.stdin, "{cmd}").map_err(EngineError::Io)?;
        self.stdin.flush().map_err(EngineError::Io)
    }

    pub fn option(&self, name: &str) -> Option<&EngineOption> {
        self.options
            .iter()
            .find(|o| o.name.eq_ignore_ascii_case(name))
    }

    /// Option setzen. Bei `Button`-Optionen `value = None`. Unbekannte
    /// Optionen werden ignoriert. Eine laufende Analyse muss vorher gestoppt sein.
    pub fn set_option(&mut self, name: &str, value: Option<&str>) -> Result<(), EngineError> {
        let Some(opt) = self.option(name) else {
            return Ok(());
        };
        let name = opt.name.clone();
        match value {
            Some(v) => self.send(&format!("setoption name {name} value {v}")),
            None => self.send(&format!("setoption name {name}")),
        }
    }

    pub fn is_searching(&self) -> bool {
        self.searching
    }

    /// Unendliche Analyse einer Stellung starten. `start_fen` ist die
    /// Ausgangsstellung (`None` = Grundstellung), `moves` die Züge bis zur
    /// Analysestellung in UCI-Schreibweise. Eine laufende Analyse wird beendet.
    pub fn analyse(
        &mut self,
        start_fen: Option<&str>,
        moves: &[String],
    ) -> Result<(), EngineError> {
        self.stop()?;
        let mut cmd = match start_fen {
            Some(fen) => format!("position fen {fen}"),
            None => "position startpos".to_string(),
        };
        if !moves.is_empty() {
            cmd.push_str(" moves ");
            cmd.push_str(&moves.join(" "));
        }
        self.send(&cmd)?;
        self.send("go infinite")?;
        self.searching = true;
        Ok(())
    }

    /// Laufende Analyse beenden.
    pub fn stop(&mut self) -> Result<(), EngineError> {
        if self.searching {
            self.send("stop")?;
            self.pending_stops += 1;
            self.searching = false;
        }
        Ok(())
    }

    /// Neue Partie ankündigen (Engine darf ihren Speicher leeren).
    pub fn new_game(&mut self) -> Result<(), EngineError> {
        self.stop()?;
        self.send("ucinewgame")
    }

    /// Neue Ausgaben abholen. Analysezeilen einer abgebrochenen Suche werden
    /// verworfen.
    pub fn poll(&mut self) -> Vec<EngineEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                EngineEvent::BestMove { .. } if self.pending_stops > 0 => self.pending_stops -= 1,
                EngineEvent::Info(_) if self.pending_stops > 0 => {}
                EngineEvent::BestMove { .. } => {
                    self.searching = false;
                    out.push(ev);
                }
                EngineEvent::Terminated => {
                    self.searching = false;
                    out.push(ev);
                }
                _ => out.push(ev),
            }
        }
        out
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.send("stop");
        let _ = self.send("quit");
        // Kurz auf geordnetes Beenden warten, dann hart beenden.
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test mit einer echten Engine, falls vorhanden (Pfad in SCHACH_TEST_ENGINE).
    #[test]
    fn echte_engine_analysiert() {
        let Ok(path) = std::env::var("SCHACH_TEST_ENGINE") else {
            return;
        };
        let mut e = Engine::start(Path::new(&path), || {}).expect("Start");
        assert!(e.option("Hash").is_some());
        e.set_option("MultiPV", Some("2")).unwrap();
        e.analyse(None, &["e2e4".into()]).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        // Stellung wechseln: alte Zeilen dürfen nicht mehr ankommen
        e.analyse(None, &["d2d4".into(), "d7d5".into()]).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let infos: Vec<_> = e
            .poll()
            .into_iter()
            .filter_map(|ev| {
                if let EngineEvent::Info(i) = ev {
                    Some(i)
                } else {
                    None
                }
            })
            .collect();
        assert!(!infos.is_empty());
        assert!(infos.iter().any(|i| i.multipv == 2));
        // In der Stellung nach 1.d4 d5 ist Weiß am Zug: kein schwarzer Zug in der PV
        assert!(infos.iter().all(|i| {
            !i.pv
                .first()
                .is_some_and(|m| m.ends_with('5') && m.starts_with('e'))
        }));
        e.stop().unwrap();
    }
}
