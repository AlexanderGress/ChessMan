# ChessMan

Desktop-Programm zum Organisieren von Schachpartien und Analysen, mit
Engine-Anbindung (geplant). Rust + egui, läuft unter Windows und Linux.

## Starten

- **Fertiges Programm:** `ChessMan.exe` doppelklicken. Eine PGN-Datei kann man
  auch per „Öffnen mit …“ oder als Argument übergeben:
  `ChessMan.exe C:\Pfad\zu\Partien.pgn`
- **Selbst bauen:** Rust über <https://rustup.rs> installieren (unter Windows
  fragt der Installer nach den „Visual Studio Build Tools“, die braucht es).
  Dann im Ordner `ChessMan`:

  ```
  cargo run --release
  ```

  Tests: `cargo test`

## Bedienung

### Organizer und Reiter

- Beim Start erscheint der Reiter **Datenbanken** (Organizer): jede gemerkte
  Datenbank als Icon (grün = PGN, rot = ChessBase) mit Partienzahl.
- „Datenbank hinzufügen …“ nimmt PGN- und ChessBase-Dateien auf (mehrere auf
  einmal möglich), „Ordner durchsuchen …“ nimmt alle Datenbanken eines Ordners
  samt Unterordnern auf (unvollständige ChessBase-Sätze wie einzelne
  „… - Copy.cbh“ werden übersprungen; ein Ordner kann auch als Argument
  übergeben werden), „Neue Datenbank …“ legt eine leere PGN-Datei an.
  Rechtsklick auf ein Icon: öffnen oder aus dem Organizer entfernen (die Datei
  bleibt erhalten). Die Liste steht in den Einstellungen.
- Doppelklick auf ein Icon öffnet einen Reiter mit der Partieliste (Suche nach
  Spieler, Turnier, ECO). Doppelklick (oder Enter) auf eine Partie öffnet sie
  in einem eigenen Brett-Reiter.
- Geänderte Datenbanken sind mit ● markiert. Strg+S speichert die Datenbank
  des aktiven Reiters (PGN direkt in die Datei; ChessBase und „Neue Partien“
  als neue PGN-Datei). Beim Schließen oder Beenden fragt ChessMan nach.

### Brett

- Figuren mit der Maus ziehen oder Figur anklicken und Zielfeld anklicken.
  Nur legale Züge werden angenommen; mögliche Zielfelder werden markiert.
- Bauernumwandlung: Auswahlfenster mit Dame, Springer, Turm, Läufer (Esc bricht ab).
- Jeder Zug landet in der Zugfolge der Partie. Ein Zug, der von der
  gespeicherten Fortsetzung abweicht, wird als Variante angelegt.
- Navigation: ← → Pos1 Ende, oder Züge in der Notation anklicken.
- Gibt es an einer Stelle mehrere Fortsetzungen, öffnet → ein Auswahlfenster:
  ↑ ↓ wählen die Variante, → (oder Enter) geht in ihr weiter, ← (oder Esc)
  schließt das Fenster. Vorausgewählt ist die Hauptfortsetzung.
- In der Notation steht jede Variante in einem eigenen Absatz; Einrückung,
  Balken und Farbe zeigen die Ebene. Die Variante, in der man gerade steht,
  ist hinterlegt.
- Rechtsklick auf einen Zug in der Notation: Variante hochstufen, ab hier löschen.
- Kommentar zum aktuellen Zug unten rechts eintragen.
- Datei-Menü: Datenbank öffnen/anlegen, neue Partie (in der Datenbank des
  aktiven Reiters), neue Partie aus FEN, speichern, PGN/FEN kopieren.
- Grafik-Kommentare (`[%cal …]` Pfeile, `[%csl …]` Felder, wie in ChessBase
  und Lichess) werden auf dem Brett gezeigt und in der Notation ausgeblendet.

## ChessBase-Datenbanken

`Datei → Datenbank öffnen (PGN, ChessBase) …` bzw. der Organizer lesen auch ChessBase-Datenbanken:

- `.cbh` (klassisches Format): Die übrigen Dateien des Satzes (`.cbg`, `.cba`,
  `.cbp`, `.cbt`, `.cbs` …) müssen im selben Ordner liegen.
- `.cbv` (ChessBase-Archiv): wird in einen temporären Ordner entpackt und
  danach wieder gelöscht.

Importiert werden Partiedaten, Varianten, Kommentare und Bewertungszeichen.
Die ChessBase-Dateien werden **nur gelesen**, nie verändert. Speichern geht als
PGN (`Datei → Datenbank speichern unter (PGN) …`).
Die Dekodierung übernimmt das Crate [`cbvault`](https://crates.io/crates/cbvault) (MIT).

## Eröffnungsfenster

Im Brett-Reiter links (ein-/ausblenden mit „Eröffnungen“ oder über das
Ansicht-Menü). Es zeigt für die Stellung auf dem Brett alle Fortsetzungen mit
Häufigkeit, Ergebnis-Balken (Weiß/Remis/Schwarz) und Durchschnitts-Elo;
ein Klick auf einen Zug spielt ihn. Quellen:

- **Lichess: Meisterpartien** – OTB-Partien von Meistern, dazu bekannte Partien
  (Link auf lichess.org).
- **Lichess: Online-Partien** – Partien auf Lichess, filterbar nach Bedenkzeit
  und Elo-Gruppen.
- **Datenbank „…“** – Statistik aus der Datenbank der angezeigten Partie,
  inklusive aller Varianten, ohne Internet.

Die Lichess-Daten sind frei (CC0). Für Abfragen verlangt Lichess seit 2026
einen persönlichen API-Token: im Fenster auf „Token auf lichess.org erstellen“
klicken (keine Rechte ankreuzen), den Token einfügen und speichern. Er steht
danach in den Einstellungen (`lichess_token`).

## Engines

- Menü „Engine → Engines verwalten …“ (oder Knopf „Engines …“ unten):
  „Engine hinzufügen …“ und die `.exe` auswählen, z. B. `stockfish.exe` oder `lc0.exe`.
  Stockfish bekommt automatisch alle CPU-Kerne bis auf einen und 256 MB Hash.
- Alle UCI-Optionen der Engine lassen sich dort einstellen (bei Lc0 z. B.
  `Backend` und `WeightsFile`). Geänderte Werte sind fett, ↺ setzt zurück.
- Zwei Analyseplätze: je eine **CPU-Engine** (z. B. Stockfish) und eine
  **GPU-Engine** (z. B. Lc0) werden vorausgewählt (unten in der jeweiligen
  Spalte oder unter „Engines verwalten“, Spalten CPU/GPU) und rechnen
  gleichzeitig nebeneinander. Jede Spalte hat eigene Knöpfe für
  Start/Pause/Beenden und eine eigene Variantenzahl.
- Jede Engine hat eine Farbe (CPU blau, GPU orange; ändern per Klick auf
  das Farbfeld in ihrer Spalte). Ihr bester Zug erscheint als Pfeil in dieser
  Farbe auf dem Brett (abschaltbar unter „Ansicht → Engine-Pfeile anzeigen“).
- Leertaste: beide Engines starten, dann abwechselnd pausieren und fortsetzen.
  In der Pause bleiben die letzten Varianten stehen, auch wenn du durch die
  Partie klickst. „Beenden“ hält die Analyse ganz an.
- Beim Speichern (Strg+S, Menü, Rückfrage beim Schließen) pausieren die
  Engines von selbst und rechnen danach weiter, auch nach „Abbrechen“. Was du
  selbst pausiert hattest, bleibt pausiert.
- Schließt du den letzten Brett-Reiter, werden die Engines beendet. Ist noch
  eine andere Partie offen, rechnen sie dort weiter, sobald sie zu sehen ist.
- Die Engine folgt jeder Stellung, die du auf dem Brett oder in der Notation ansteuerst.
- „Varianten“ legt fest, wie viele beste Züge gezeigt werden (MultiPV).
- ▶ spielt den ersten Zug einer Engine-Variante, ＋ übernimmt die ganze
  Variante in die Partie.
- Bewertungen sind immer aus Sicht von Weiß (+ = Weiß steht besser,
  #5 = Matt in 5). In Klammern: Gewinn/Remis/Verlust-Wahrscheinlichkeit.
- „Engine → Nach Engine-Updates suchen …“ fragt bei GitHub die neuesten
  offiziellen Versionen von Stockfish und Lc0 ab, lädt auf Knopfdruck die
  passende Windows-Version herunter, entpackt sie nach
  `%LOCALAPPDATA%\ChessMan\engines` und stellt den Engine-Eintrag um
  (Einstellungen bleiben erhalten, bei Lc0 auch die bisherige Netz-Datei).
  Alte Versionen werden nicht gelöscht.
- Die Einstellungen liegen in `%APPDATA%\ChessMan\settings.toml`.

## Aufbau (Module)

| Crate            | Aufgabe                                                        |
|------------------|----------------------------------------------------------------|
| `schach-core`    | Brett, Züge, Regeln, FEN, SAN (dünne Schicht über `shakmaty`)  |
| `schach-game`    | Partie als Variantenbaum mit Kommentaren und NAGs              |
| `schach-formats` | PGN lesen/schreiben (UTF-8 und Windows-1252)                   |
| `schach-engine`  | UCI-Engines starten und steuern (Stockfish, Lc0, …)            |
| `schach-update`  | Engine-Updates: GitHub-Releases abfragen, laden, entpacken     |
| `schach-explorer` | Eröffnungsstatistik: Lichess-Explorer und eigene Datenbanken  |
| `schach-chessbase` | ChessBase-Import (CBH, CBV), nur lesend, über `cbvault`      |
| `schach-gui`     | Oberfläche: Brett, Notation, Partieliste, Analyse, Engines     |

Geplant: `schach-db` (eigene SQLite-Datenbank mit Suche).

## Lizenz

GPL-3.0-or-later. Verwendet `shakmaty` (GPL-3.0), `cbvault` (MIT) und die Figuren „cburnett“
von Colin M.L. Burnett (GPLv2+).
