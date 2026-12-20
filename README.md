# ArchiveTool

Ein modularer Archivmanager in Rust mit getrennten Anwendungen für CLI und GUI.

## Komponenten

- `archive-core`: gemeinsame Archivfunktionen
- `archive-cli`: Kommandozeilenprogramm
- `archive`: grafischer Archivmanager auf Basis von egui/eframe

## Aktueller Stand (0.2.0)

- ZIP: Archiv öffnen, Einträge auflisten, einzelne Dateien, Auswahlen oder das
  gesamte Archiv extrahieren, ZIP und 7z erstellen, Dateien hinzufügen/ersetzen,
  Einträge umbenennen/löschen und Integrität testen.
- 7z: Archiv öffnen, Einträge auflisten, Dateien, Auswahlen oder das gesamte
  Archiv extrahieren und Integrität testen.
- TAR und TAR.GZ: Archive öffnen, Einträge auflisten, Dateien, Auswahlen oder
  das gesamte Archiv extrahieren und Integrität testen.
- TAR.BZ2, TAR.XZ, TAR.ZST und TAR.LZ4: Archive öffnen, Einträge auflisten,
  Dateien, Auswahlen oder das gesamte Archiv extrahieren und Integrität testen.
- CPIO (newc) und CAB (MSZIP/LZX): Archive öffnen, Einträge auflisten,
  Dateien, Auswahlen oder das gesamte Archiv extrahieren und Integrität testen.
- GUI: Office-Ribbon mit Icons, Mehrfachauswahl (Strg/Umschalt),
  Kontextmenü, sortierbare Spalten, Entpacken, Hinzufügen, Umbenennen,
  Löschen mit Bestätigung, Testen, Eigenschaften und Drag & Drop zum Öffnen
  von Archiven oder Hinzufügen von Dateien und Ordnern zu ZIP.
- GUI: Einzelne Dateien aus ZIP temporär im Standardeditor bearbeiten und nach
  ausdrücklicher Bestätigung geprüft ins Archiv übernehmen.
- GUI: Unter Windows öffnet der Ribbon-Button „Explorer“ zwei Checkboxen für
  „Öffnen mit“ und die Standardzuordnung. Windows kann eine Bestätigung in den
  Standard-App-Einstellungen verlangen.
- Die GUI speichert die sortierte und gefilterte Ansicht bis zur nächsten
  Änderung der Suche, Sortierung oder Archivliste.
- CLI: `list`, `extract`, `create`, `add`, `rename`, `replace`, `delete`,
  `test`, `info`.

7z kann erstellt, geöffnet, extrahiert und geprüft werden. TAR, TAR.GZ,
TAR.BZ2, TAR.XZ, TAR.ZST, TAR.LZ4, CPIO und CAB können gelesen und entpackt
werden. Bearbeitungen bestehender 7z-, TAR- und TAR.GZ-Archive sind noch nicht
unterstützt.

## Voraussetzungen

- Rust stable mit Edition 2024
- Unter Linux gegebenenfalls Systempakete für die Fenster-/Grafikbibliotheken von eframe

## Bauen

```bash
cargo build --workspace --release
```

## CLI

```bash
cargo run -p archive-cli -- list beispiel.zip
cargo run -p archive-cli -- list beispiel.tar.gz
cargo run -p archive-cli -- list beispiel.cpio
cargo run -p archive-cli -- list beispiel.cab
cargo run -p archive-cli -- extract beispiel.zip --entry config/settings.ini --output ./output
cargo run -p archive-cli -- extract beispiel.zip --output ./output
cargo run -p archive-cli -- extract beispiel.tar.gz --output ./output
cargo run -p archive-cli -- create neu.zip ./datei.txt ./ordner
cargo run -p archive-cli -- create neu.7z ./datei.txt ./ordner
cargo run -p archive-cli -- add neu.zip ./weitere-datei.txt
cargo run -p archive-cli -- rename neu.zip ordner/alt.txt ordner/neu.txt
cargo run -p archive-cli -- replace neu.zip ordner/neu.txt ./aktualisiert.txt
cargo run -p archive-cli -- delete neu.zip datei.txt
cargo run -p archive-cli -- test neu.zip
cargo run -p archive-cli -- info neu.zip
```

Mehrere Einträge lassen sich mit wiederholtem `--entry` auswählen. Ohne
`--entry` wird das gesamte Archiv entpackt.

## GUI

```bash
cargo run -p archive
```

Ein optional übergebener Archivpfad wird beim Start geöffnet:

```bash
cargo run -p archive -- beispiel.zip
```

Die Explorer-Registrierung verwendet die Dateiendungen `zip`, `7z`, `tar`,
`tgz`, `tbz2`, `tbz`, `txz`, `tzst`, `tlz4`, `cpio` und `cab`.
Bei mehrteiligen Endungen wie `.tar.gz` kann die Auswahl über „Öffnen mit“
von der Windows-Zuordnung für die letzte Endung abhängen.

## Sicherheitshinweis

Die Extraktion prüft Archivpfade gegen Path Traversal. Die erste Version ist ein Entwicklungsstand und sollte noch nicht als Ersatz für etablierte Archivmanager mit beliebigen nicht vertrauenswürdigen Archiven eingesetzt werden. Größenlimits, umfangreiche Fuzz-Tests und weitere Schutzmaßnahmen sind noch auszubauen.
