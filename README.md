# ArchiveTool

ArchiveTool ist ein Archivmanager mit grafischer Oberfläche und Kommandozeile. Damit können Sie Archive öffnen, Inhalte ansehen und Dateien entpacken. ZIP-, 7z- und TAR-Archive lassen sich auch erstellen und bearbeiten.

## Herunterladen und starten

1. Öffnen Sie die [GitHub Releases](https://github.com/wiederda/ArchiveTool/releases).
2. Laden Sie beim gewünschten Release die Datei für Ihr Betriebssystem herunter.
3. Entpacken Sie den Download, falls er als ZIP-Datei vorliegt.
4. Starten Sie die grafische Anwendung `archive` (unter Windows `archive.exe`).

Sie können auch ein Archiv übergeben, zum Beispiel `archive beispiel.zip`. Unter Windows können Sie die Dateizuordnung anschließend über **Explorer** einrichten.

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

Starten Sie `archive-cli` aus dem entpackten Release-Ordner oder über den vollständigen Dateipfad. Unter Windows heißt das Programm `archive-cli.exe`. Die Beispiele setzen voraus, dass das Programm über seinen Namen erreichbar ist. In PowerShell verwenden Sie im Release-Ordner beispielsweise `.\archive-cli.exe list beispiel.zip`. Unter Linux können Sie dort `./archive-cli` verwenden.

```bash
archive-cli list beispiel.zip
archive-cli extract beispiel.zip --output ./ausgabe
archive-cli extract beispiel.zip --entry ordner/datei.txt --output ./ausgabe
archive-cli create neu.zip ./datei.txt ./ordner
archive-cli add neu.zip ./weitere-datei.txt
archive-cli rename neu.zip datei.txt neu.txt
archive-cli replace neu.zip neu.txt ./aktualisiert.txt
archive-cli delete neu.zip neu.txt
archive-cli test neu.zip
archive-cli info neu.zip
```

Ohne `--entry` wird das gesamte Archiv entpackt. Für mehrere Einträge wiederholen Sie `--entry`. Hilfe erhalten Sie mit `archive-cli --help` oder beispielsweise `archive-cli extract --help`.

Verwenden Sie bei unbekannten Archiven möglichst eine vertrauenswürdige Quelle und prüfen Sie den verfügbaren Speicherplatz vor dem Entpacken. ArchiveTool befindet sich in der Entwicklung.

Technische Änderungen stehen in [CHANGES.md](CHANGES.md).
