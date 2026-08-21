# TODO-Liste: jxhn TUI Polishing

## Zusammenfassung
Diese Liste fasst die notwendigen Schritte zusammen, um die jxhn-TUI an die Wireframes und die gewünschte Benutzererfahrung anzupassen. Der Fokus liegt auf Layout-Stabilität, visueller Aufwertung, funktionalen Menüs und sauberer Interaktion.

## Schritt 1: Layout und Stabilität
**Ziel:** Das Layout muss stabil sein, auch bei Größenänderungen des Terminals, und die Komponenten korrekt anordnen.
- **1.1 Splitter-Problem beheben:** `ratatui::layout::Split` ist zu unflexibel. Es muss durch eine manuelle Layout-Berechnung (z.B. `AppLayout`) ersetzt werden, die die verfügbare Höhe intelligent zwischen Chat, Sidebar, Composer und Footer aufteilt.
- **1.2 Composer-Widget:** Der Composer muss von `Paragraph` auf `tui_textarea::TextArea` umgestellt werden, um Placeholder-Text und bessere Eingabeverarbeitung zu ermöglichen.
- **1.3 Sidebar-Implementierung:** Die leere `sidebar.rs` muss mit einer echten Liste der verfügbaren Modelle/Provider gefüllt werden. Sie sollte sich dynamisch an die verfügbare Höhe anpassen.
- **1.4 Resize-Handling:** Sicherstellen, dass alle `render`-Methoden und das Layout bei `Resize`-Events nicht abstürzen und sich korrekt neu berechnen.

## Schritt 2: Visuelle Aufwertung und Status
**Ziel:** Die TUI sollte modern aussehen und klare Rückmeldung über den Systemzustand geben.
- **2.1 Spinner und Ladezustand:** Der bestehende `spinner_frame` und die `running`-Variable müssen genutzt werden, um einen Ladezustand (z.B. "Arbeitet..." oder ein animierter Spinner) über dem Composer oder in einer Fußzeile anzuzeigen, während das Modell antwortet.
- **2.2 Footer/Statusbar:** Eine neue Fußzeile muss hinzugefügt werden, die aktuelle Metadaten anzeigt: Aktiver Provider, Modell, Token-Nutzung, und vielleicht eine Uhrzeit oder den Verbindungsstatus.
- **2.3 Theme-Anpassungen:** Die `Theme`-Struktur muss so erweitert werden, dass sie Farben und Stile für den Footer, den Spinner und die Sidebar bereitstellt. Die Wireframes zeigen einen dunklen, abgegrenzten Stil.
- **2.4 Nachrichten-Ausrichtung:** Die Nachrichten im Chat müssen korrekt ausgerichtet werden: Benutzer-Nachrichten rechts, Assistent-Nachrichten links. Hierfür muss die `render_chat`-Logik angepasst werden, möglicherweise mit `Alignment::Right` für den Nutzer.

## Schritt 3: Funktionale Menüs und Interaktion
**Ziel:** Auswahlmöglichkeiten sollen über echte, steuerbare Menüs erfolgen, nicht über Slash-Befehle.
- **3.1 Einstellungen-Menü (`/settings`):** Der `SelectorKind::Settings` muss funktional gemacht werden. Es sollte ein Overlay-Menü geben, um verschiedene Einstellungen (z.B. Theme, Standard-Modell) zu ändern. Dies erfordert einen neuen Zustand im `App`-Struct.
- **3.2 Provider-Menü (`/provider`):** Die Provider-Umschaltung muss über ein Menü erfolgen, das die verfügbaren Provider listet und die Auswahl ermöglicht. Die `provider_setup.rs` kann hier als Referenz dienen.
- **3.3 Slash-Befehle bereinigen:** `/help` sollte eine Hilfe-Übersicht in einem Overlay zeigen. `/clear` und `/exit` sollten korrekt implementiert werden. `/model` und `/compact` können als Schnellzugriffe auf Menüs dienen oder entfernt werden, wenn die Menüs über Tastenkürzel erreichbar sind.
- **3.4 Menü-Navigation:** Definieren, wie man durch Menüs navigiert (z.B. Pfeiltasten, Enter zum Auswählen, Esc zum Schließen) und sicherstellen, dass diese Eingaben nicht an den Composer weitergeleitet werden.

## Schritt 4: Code-Qualität und Tests
**Ziel:** Die Änderungen müssen robust sein und die bestehende Funktionalität nicht zerstören.
- **4.1 TDD für neue Widgets:** Für neue Komponenten wie den Footer oder die Sidebar sollten zuerst Tests geschrieben werden, die das Rendering in einem `TestBackend` prüfen.
- **4.2 TestBackend-Tests erweitern:** Die bestehenden Tests in `lib.rs` (z.B. `renders_status`) müssen aktualisiert werden, um die neuen UI-Elemente zu berücksichtigen.
- **4.3 Refactoring:** Die `render`-Funktion in `lib.rs` wird sehr groß. Es sollte geprüft werden, ob man die Logik für Modals oder die Fußzeile in separate Funktionen auslagern kann.
- **4.4 Clippy und Formatierung:** Nach jeder größeren Änderung `cargo clippy` und `cargo fmt` laufen lassen, um Code-Qualität sicherzustellen.

## Abhängigkeiten
- Schritt 1 muss vor Schritt 2 und 3 abgeschlossen sein, da die Layout-Änderungen die Grundlage für alle visuellen und funktionalen Verbesserungen bilden.
- Schritt 2 und 3 können teilweise parallelisiert werden, sobald das Layout steht.
- Schritt 4 sollte kontinuierlich während der Entwicklung durchgeführt werden.

## Akzeptanzkriterien
- [ ] Die TUI stürzt bei Terminal-Resize nicht ab.
- [ ] Der Composer zeigt einen Placeholder-Text an und ermöglicht mehrzeilige Eingaben.
- [ ] Eine Fußzeile zeigt Provider, Modell und Token-Nutzung an.
- [ ] Ein Ladezustand wird während des Streamings angezeigt.
- [ ] Benutzer-Nachrichten sind im Chat rechts ausgerichtet, Assistent-Nachrichten links.
- [ ] Ein `/provider`-Menü ermöglicht das Umschalten des Providers.
- [ ] Ein `/settings`-Menü ermöglicht das Ändern von Basis-Einstellungen.
- [ ] Alle bestehenden Tests laufen erfolgreich durch.