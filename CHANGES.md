# Technische Änderungen

## Stand 0.2.2

- Gemeinsame Archivfunktionen in `archive-core`, Kommandozeile in `archive-cli` und grafische Anwendung in `archive`.
- GUI mit Ribbon, sortierbarer und filterbarer Eintragsliste, Mehrfachauswahl, Kontextmenü und Drag & Drop.
- Dialog zum Erstellen von Archiven sowie externe Bearbeitung einzelner Dateien mit bestätigter Übernahme.
- Verschachtelte Archive werden temporär schreibgeschützt geöffnet. Die Navigation führt zum übergeordneten Archiv zurück.
- Windows-Explorer-Dialog mit getrennten Einstellungen für „Öffnen mit“ und die Standard-App.
- TAR-Unterstützung für unkomprimierte Archive sowie Gzip, Bzip2, XZ, Zstandard und LZ4.
- Änderungen an TAR und 7z schreiben das Archiv vollständig neu. Verschlüsselte 7z-Archive und Anti-Einträge werden beim Bearbeiten nicht unterstützt.
- ISO-9660-Verzeichnisse werden über den primären Verzeichnisbaum gelesen. Joliet und Rock Ridge werden nicht ausgewertet.
- CLI-Befehle für Auflistung, Extraktion, Erstellung, Änderung, Prüfung und Informationen.
- Plattformfunktionen werden über die `rust-core`-Pakete für Dateisystem, Plattform und Explorer eingebunden.
