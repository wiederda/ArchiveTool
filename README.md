# ArchiveTool

ArchiveTool ist ein Archivmanager mit grafischer Oberfläche und Kommandozeile. Damit können Sie Archive öffnen, Inhalte ansehen und Dateien entpacken. ZIP-, 7z- und TAR-Archive lassen sich auch erstellen und bearbeiten.

## Starten

Öffnen Sie die grafische Anwendung. Wenn Sie das Programm aus dem Quellcode starten, führen Sie im Projektordner `cargo run -p archive` aus. Ein Archiv lässt sich direkt mitgeben, zum Beispiel `cargo run -p archive -- beispiel.zip`.

## Ein Archiv öffnen und entpacken

1. Klicken Sie auf **Öffnen** und wählen Sie ein Archiv aus. Sie können eine Archivdatei auch in das Fenster ziehen.
2. Markieren Sie die gewünschten Einträge. Mit Strg wählen Sie einzelne Einträge zusätzlich aus, mit Umschalt einen zusammenhängenden Bereich.
3. Klicken Sie auf **Entpacken** und wählen Sie den Zielordner.

Mit **Testen** prüfen Sie das Archiv. **Eigenschaften** zeigt Informationen zum geöffneten Archiv.

Enthält ein Archiv ein weiteres Archiv, öffnen Sie es per Doppelklick. Verschachtelte Archive werden schreibgeschützt geöffnet. Mit **Zurück** gelangen Sie zum übergeordneten Archiv.

## Ein Archiv erstellen

1. Klicken Sie auf **Erstellen**.
2. Fügen Sie im Fenster **Neues Archiv erstellen** Dateien oder Ordner hinzu.
3. Legen Sie den Namen und Speicherort sowie das Archivformat fest.
4. Klicken Sie auf **Archiv erstellen**.

## Inhalte ändern

Öffnen Sie ein bearbeitbares Archiv. Über die Schaltflächen können Sie Dateien und Ordner hinzufügen. Sie können Dateien und Ordner auch in das Fenster ziehen.

- **Umbenennen** ändert den Namen des ausgewählten Eintrags.
- **Löschen** entfernt ausgewählte Einträge nach einer Bestätigung.
- **Extern bearbeiten** öffnet eine ausgewählte Datei im Standardprogramm. Speichern Sie die Datei dort und bestätigen Sie anschließend in ArchiveTool die Übernahme.

Bei 7z und TAR wird das Archiv für Änderungen vollständig neu geschrieben. Erweiterte TAR-Metadaten können dabei verloren gehen. Verschlüsselte 7z-Archive und 7z-Archive mit Anti-Einträgen können derzeit nicht bearbeitet werden.

## Windows-Explorer einrichten

Klicken Sie unter Windows auf **Explorer**. Im Fenster **Windows-Explorer** können Sie **In „Öffnen mit“ anzeigen** und **Als Standard-App registrieren** auswählen. Windows kann eine zusätzliche Bestätigung in den Standard-App-Einstellungen verlangen. Bei mehrteiligen Endungen wie `.tar.gz` hängt die Zuordnung auch von der letzten Endung ab.

## Unterstützte Formate

| Format | Öffnen und entpacken | Erstellen und bearbeiten |
| --- | --- | --- |
| ZIP, 7z | Ja | Ja |
| TAR, TAR.GZ, TAR.BZ2, TAR.XZ, TAR.ZST, TAR.LZ4 | Ja | Ja |
| ISO 9660 | Ja | Nein |

Bei ISO-Dateien werden die Namen aus dem primären ISO-9660-Verzeichnis angezeigt. Joliet und Rock Ridge werden derzeit nicht ausgewertet.

## Kommandozeile

Die folgenden Beispiele starten das Programm aus dem Projektordner. Bei einem bereits gebauten Programm können Sie stattdessen `archive-cli` verwenden.

```bash
cargo run -p archive-cli -- list beispiel.zip
cargo run -p archive-cli -- extract beispiel.zip --output ./ausgabe
cargo run -p archive-cli -- extract beispiel.zip --entry ordner/datei.txt --output ./ausgabe
cargo run -p archive-cli -- create neu.zip ./datei.txt ./ordner
cargo run -p archive-cli -- add neu.zip ./weitere-datei.txt
cargo run -p archive-cli -- rename neu.zip datei.txt neu.txt
cargo run -p archive-cli -- replace neu.zip neu.txt ./aktualisiert.txt
cargo run -p archive-cli -- delete neu.zip neu.txt
cargo run -p archive-cli -- test neu.zip
cargo run -p archive-cli -- info neu.zip
```

Ohne `--entry` wird das gesamte Archiv entpackt. Für mehrere Einträge wiederholen Sie `--entry`. Hilfe erhalten Sie mit `cargo run -p archive-cli -- --help` oder beispielsweise `cargo run -p archive-cli -- extract --help`.

## Aus dem Quellcode bauen

Sie benötigen eine aktuelle stabile Rust-Version mit Unterstützung für Edition 2024. Unter Linux können zusätzlich Systempakete für die Fenster- und Grafikbibliotheken erforderlich sein. Unter Windows wird für die Programm-Icons ein Ressourcencompiler benötigt. Der Build sucht das Windows SDK für MSVC oder verwendet `windres` für GNU. Bei Bedarf können Sie den Compilerpfad über `RC` angeben.

```bash
cargo build --workspace --release
```

Die Programme liegen anschließend unter `target/release` als `archive` und `archive-cli`, unter Windows mit der Endung `.exe`.

Verwenden Sie bei unbekannten Archiven möglichst eine vertrauenswürdige Quelle und prüfen Sie den verfügbaren Speicherplatz vor dem Entpacken. ArchiveTool befindet sich in der Entwicklung.

Technische Änderungen stehen in [CHANGES.md](CHANGES.md).
