# Provider-Integration: Persistente Konfiguration und providerübergreifende Modellwahl

## TL;DR
> **Summary**: Die vorhandenen Provider werden einmalig in einem TUI-Einstellungsdialog konfiguriert. Im Chat gibt es eine einzige Modellwahl über alle Provider, wobei jede Auswahl Provider und Modell atomar setzt und dauerhaft gespeichert wird.
> **Deliverables**: Rückwärtskompatible TOML-Präferenzen, zentrale providerübergreifende Modellaggregation, TUI-Einstellungen, atomare Modell-/Providerwahl, TDD-Tests.
> **Effort**: Large
> **Parallel**: YES - 3 waves
> **Critical Path**: Schema/Identität → Provider-Aggregation → TUI-Einstellungen/Selection → Regression

## Context
### Original Request
Provider sollen wie in OpenCode einmalig hinzugefügt/konfiguriert werden. Der zuletzt gewählte Provider soll gemerkt werden; danach soll der Nutzer nur Modelle wählen. Modelle aller authentifizierten Provider sollen sichtbar sein, wobei die Modellwahl den Provider implizit wechselt.

### Interview Summary
- Umfang: vorhandene Provider konfigurieren, keine dynamische Provider-Registry.
- Konfiguration: TUI-Einstellungsdialog.
- Verfügbarkeit: Provider ist verfügbar, wenn Model-Listing erfolgreich war.
- Kein verfügbarer Provider: Einstellungsdialog öffnen.
- Auswahl: eine providerübergreifende Modellliste; Providerwechsel erfolgt über die Modellwahl.
- Tests: TDD.

### Metis Review (gaps addressed)
- Providerqualified identity statt barem Model-ID-String wegen Kollisionen.
- Stabile Reihenfolge: Provider-Deklarationsreihenfolge, innerhalb dessen Provider-Listing-Reihenfolge.
- Gültige gespeicherte Auswahl nur bei aktuellem erfolgreichen Listing wiederherstellen; sonst deterministischer Fallback.
- Listing-Fehler blendet den Provider aus, löscht aber seine Konfiguration nicht.
- Einstellungen werden erst bei Bestätigung übernommen; Abbrechen ist ohne Seiteneffekte.
- Keine Secrets in Logs, Debug-Ausgaben oder Fehlermeldungen.

## Work Objectives
### Core Objective
Den Provider-/Modellfluss so ändern, dass Konfiguration und Providerwahl dauerhaft verwaltet werden, während die normale Chat-Auswahl ausschließlich providerqualifizierte Modelle anbietet.

### Deliverables
- Persistierte `selected_provider`-/`selected_model`-Präferenz mit Default/Migration.
- Providerqualifizierte, stabil geordnete Modelloptionen.
- Zentrale Aggregation erfolgreicher Listings aus `run_chat()`/Provider-Schicht.
- TUI-Einstellungsdialog mit Apply/Cancel.
- Startup-/Fehlerzustände und atomare Auswahl.
- Unit-/TUI-/Storage-Tests nach TDD.

### Definition of Done
- `cargo fmt --all --check` erfolgreich.
- `cargo clippy --workspace --all-targets --all-features -- -D warnings` erfolgreich.
- `cargo test --workspace --all-features` erfolgreich.
- `cargo build --workspace --release` erfolgreich.
- Alle in den TODOs genannten QA-Szenarien bestanden.

### Must Have
- Rückwärtskompatibles Laden bestehender `config.toml`-Dateien.
- Provider und Modell werden durch eine Auswahl gemeinsam geändert.
- Fehlgeschlagene Listings verhindern keine Nutzung anderer Provider.
- Konfigurierte Provider werden bei temporärem Listing-Fehler nicht gelöscht.
- Keine Credential-Leaks.

### Must NOT Have
- Keine dynamische Plugin-/Provider-Registry.
- Keine neue Persistenzschicht.
- Keine neuen Provider-Implementierungen.
- Keine Speicherung von Secrets in der neuen Auswahlpräferenz.
- Kein separater Provider-Selector im normalen Modellwahlfluss.

## Verification Strategy
> ZERO HUMAN INTERVENTION - all verification is agent-executed.
- Test decision: TDD + bestehende Rust-Inline-Tests, Storage-Tests und Ratatui `TestBackend`.
- QA policy: Jeder Umsetzungsschritt enthält Happy-/Failure-Szenarien.
- Evidence: `.sisyphus/evidence/task-{N}-{slug}.{ext}`

## Execution Strategy
### Parallel Execution Waves
Wave 1: Persistenzvertrag, providerqualifizierte Identität/Ordering, Testfixtures.
Wave 2: Provideraggregation und TUI-Einstellungs-/Auswahlfluss.
Wave 3: End-to-end Regression, Credential-Safety und CI-Verifikation.

### Dependency Matrix (full, all tasks)
| Task | Blocked by | Blocks |
|---|---|---|
| 1. Persistenzschema | — | 3, 4 |
| 2. Modellidentität und Aggregation-Vertrag | — | 3, 4 |
| 3. Provideraggregation/Startup | 1, 2 | 4, 5 |
| 4. TUI-Einstellungen und Modellwahl | 1, 2, 3 | 5 |
| 5. Vollständige Verifikation | 3, 4 | — |

### Agent Dispatch Summary
Wave 1 → 2 tasks → quick/deep Rust work
Wave 2 → 2 tasks → deep/visual-engineering
Wave 3 → 1 task → unspecified-high QA

## TODOs

- [x] 1. Persistenzschema für aktive Provider-/Modellauswahl erweitern

  **What to do**: `crates/jxhn-storage/src/lib.rs` um rückwärtskompatible Auswahlfelder (`selected_provider`, `selected_model` oder äquivalente providerqualifizierte Struktur) erweitern. Defaults für alte TOML-Dateien festlegen, bestehende Providerfelder unverändert erhalten und Load/Save über die vorhandene `Config::load_or_create`-Logik führen. Keine Secrets in der Auswahlpräferenz speichern.

  **Must NOT do**: Keine zweite Konfigurationsdatei, keine Migration durch Löschen fremder Felder, keine Credential-Speicherung.

  **Recommended Agent Profile**:
  - Category: `quick` - Reason: abgegrenztes Storage-Schema mit vorhandenen Mustern.
  - Skills: `[]` - keine Zusatz-Skills erforderlich.
  - Omitted: `playwright` - keine Browser-UI.

  **Parallelization**: Can Parallel: YES | Wave 1 | Blocks: 3, 4 | Blocked By: —

  **References**:
  - Pattern: `crates/jxhn-storage/src/lib.rs:62-171` - bestehende Config-/Provider-Defaults.
  - Pattern: `crates/jxhn-storage/src/lib.rs:214` - `Config::load_or_create`.
  - Test: `crates/jxhn-storage/src/lib.rs:267-287` - Migration- und Roundtrip-Muster.

  **Acceptance Criteria**:
  - [ ] Alte TOML-Konfiguration ohne neue Felder lädt erfolgreich und erhält bestehende Werte.
  - [ ] Neue Auswahl wird gespeichert, geladen und provider-/modellgenau wiederhergestellt.
  - [ ] Fehlende oder ungültige Felder führen zu dokumentiertem Default statt Parse-Fehler.
  - [ ] Storage-Tests werden zuerst rot und danach grün ausgeführt.

  **QA Scenarios**:
  ```
  Scenario: Backward-compatible config roundtrip
    Tool: Bash
    Steps: Run cargo test -p jxhn-storage config_defaults_migrate_missing_version database_roundtrip -- --nocapture.
    Expected: Alte Config lädt; Auswahl roundtripped; unrelated provider settings bleiben unverändert.
    Evidence: .sisyphus/evidence/task-1-storage-roundtrip.txt

  Scenario: Secret is not persisted
    Tool: Bash
    Steps: Run storage tests with a sentinel credential and inspect serialized selection/debug output.
    Expected: Sentinel credential is absent from selection persistence and output.
    Evidence: .sisyphus/evidence/task-1-secret-safety.txt
  ```

  **Commit**: YES | Message: `feat(storage): persist active provider model` | Files: [`crates/jxhn-storage/src/lib.rs`]

- [x] 2. Providerqualifizierte Modelloption und stabile Aggregation definieren

  **What to do**: Einen internen Auswahlwert mit mindestens `provider_id` und `model_id` einführen. Provider in deklarierter Reihenfolge und Modelle in Listing-Reihenfolge aggregieren; gleiche Model-IDs verschiedener Provider getrennt halten. Anzeige bei Kollisionen mit Providername eindeutig machen.

  **Must NOT do**: Nicht anhand eines nackten Model-Strings identifizieren; keine HashMap-Iteration als sichtbare Reihenfolge.

  **Recommended Agent Profile**:
  - Category: `deep` - Reason: Vertrag betrifft Core, Provider und TUI ohne neue Registry.
  - Skills: `[]` - bestehende Rust-Muster genügen.
  - Omitted: `playwright` - keine Browseroberfläche.

  **Parallelization**: Can Parallel: YES | Wave 1 | Blocks: 3, 4 | Blocked By: —

  **References**:
  - Type: `crates/jxhn-core/src/lib.rs:77-120` - `ModelInfo` und `ChatBackend`.
  - State: `crates/jxhn-tui/src/model.rs:81-94` - Selector-/Optionsmodell.
  - State: `crates/jxhn-tui/src/app.rs:9-25` - aktuelle Provider-/Modellfelder.

  **Acceptance Criteria**:
  - [ ] Gleiche Model-ID von zwei Providern bleibt als zwei Werte unterscheidbar.
  - [ ] Gleiche Eingaben ergeben immer dokumentierte Provider-/Listing-Reihenfolge.
  - [ ] Jeder Auswahlwert bestimmt seinen Provider ohne zusätzliche Stringsuche.

  **QA Scenarios**:
  ```
  Scenario: Same model ID across providers
    Tool: Bash
    Steps: Run the model-option unit test with ollama and chatgpt both returning `chat`.
    Expected: Two entries exist and each activates its own provider ID.
    Evidence: .sisyphus/evidence/task-2-qualified-model-id.txt

  Scenario: Stable ordering
    Tool: Bash
    Steps: Run ordering tests with repeated and reversed construction orders.
    Expected: Visible order follows provider declaration then listing order.
    Evidence: .sisyphus/evidence/task-2-ordering.txt
  ```

  **Commit**: YES | Message: `refactor(core): qualify model selections by provider` | Files: [`crates/jxhn-core/src/lib.rs`, `crates/jxhn-tui/src/model.rs`]

- [x] 3. Erfolgreiche Provider-Listings zentral laden und Startup-Zustände modellieren

  **What to do**: `crates/jxhn-cli/src/main.rs:119-194` so erweitern, dass Provider zentral konfiguriert, Models gesammelt und nur erfolgreiche Listings in die gemeinsame Optionliste übernommen werden. Gültige gespeicherte Auswahl restaurieren; sonst den ersten stabil geordneten Eintrag wählen und Präferenz aktualisieren. „Keine Provider konfiguriert“, „Modelle verfügbar“ und „alle Listings fehlgeschlagen“ getrennt modellieren.

  **Must NOT do**: Listing-Fehler löschen keine Provider-Konfiguration; keine Providerkonstruktion in der TUI duplizieren; keine Secrets loggen.

  **Recommended Agent Profile**:
  - Category: `deep` - Reason: verbindet Storage, Provider-Backend und Startup.
  - Skills: `[]` - keine externe API nötig.
  - Omitted: `playwright` - TUI-Backend genügt.

  **Parallelization**: Can Parallel: NO | Wave 2 | Blocks: 4, 5 | Blocked By: 1, 2

  **References**:
  - Pattern: `crates/jxhn-cli/src/main.rs:119-194` - zentrale Providerassemblierung.
  - API: `crates/jxhn-core/src/lib.rs:108-120` - `ChatBackend::list_models`.
  - Existing behavior: `crates/jxhn-tui/src/lib.rs:55-60` - aktuelle Initialauswahl.

  **Acceptance Criteria**:
  - [ ] Nur erfolgreich gelistete Provider liefern Auswahloptionen.
  - [ ] Gültige Auswahl wird restored; ungültige Auswahl fällt deterministisch zurück und wird gespeichert.
  - [ ] Ein Listing-Fehler lässt andere Provider nutzbar und erhält die fehlerhafte Konfiguration.
  - [ ] Null konfigurierte Provider und all-failed Listings liefern unterschiedliche Zustände.

  **QA Scenarios**:
  ```
  Scenario: One provider fails, another remains usable
    Tool: Bash
    Steps: Run aggregation tests with ollama success and chatgpt listing failure.
    Expected: Only ollama models are selectable; chatgpt configuration remains persisted.
    Evidence: .sisyphus/evidence/task-3-partial-provider-failure.txt

  Scenario: All listings fail
    Tool: Bash
    Steps: Run startup test with two configured providers whose list_models calls fail.
    Expected: No backend activates; settings/retry state is returned; no panic.
    Evidence: .sisyphus/evidence/task-3-all-provider-failure.txt
  ```

  **Commit**: YES | Message: `feat(cli): aggregate available provider models` | Files: [`crates/jxhn-cli/src/main.rs`]

- [x] 4. TUI-Einstellungen und atomare providerübergreifende Modellwahl umsetzen

  **What to do**: In `crates/jxhn-tui/src/lib.rs`, `app.rs`, `model.rs` und bei Bedarf `widgets/selector.rs` einen Einstellungen-Dialog für vorhandene Provider mit Apply/Cancel ergänzen. Im normalen Chatfluss zeigt `Ctrl+M` nur die flache providerqualifizierte Modellliste; Enter setzt Provider, Backend und Modell in einer Transition und persistiert die Auswahl. Bei keinem verfügbaren Provider öffnet Startup Settings. Kollisionen werden mit Providername angezeigt.

  **Must NOT do**: Keine Live-Mutation vor Apply; kein notwendiger Provider-then-Model-Schritt; keine Credentials in UI-Fehlertexten/Debug-Ausgaben.

  **Recommended Agent Profile**:
  - Category: `visual-engineering` - Reason: TUI-Dialog- und Interaktionszustände müssen konsistent sein.
  - Skills: `[]` - Ratatui-TestBackend genügt.
  - Omitted: `playwright` - keine Browseroberfläche.

  **Parallelization**: Can Parallel: NO | Wave 2 | Blocks: 5 | Blocked By: 1, 2, 3

  **References**:
  - Interaction: `crates/jxhn-tui/src/lib.rs:236-252` - aktuelle Ctrl+P/Ctrl+M-Shortcuts.
  - State: `crates/jxhn-tui/src/app.rs:9-25` - Provider/Model-State.
  - Selector: `crates/jxhn-tui/src/model.rs:81-94`, `crates/jxhn-tui/src/widgets/selector.rs:12-41` - Modal-/Render-Muster.
  - Tests: `crates/jxhn-tui/src/lib.rs:299-369` - TestBackend und Selector-Interaktionen.

  **Acceptance Criteria**:
  - [ ] Modellwahl enthält Modelle aller erfolgreichen Provider und setzt zugehörigen Provider/Backend atomar.
  - [ ] Gültige gespeicherte Auswahl wird beim Start angezeigt; ungültige wird nicht aktiviert.
  - [ ] Apply speichert Änderungen und baut die Modellliste neu auf; Cancel lässt Runtime und TOML unverändert.
  - [ ] Kein verfügbarer Provider öffnet Settings statt eine ungültige Chat-Session zu starten.
  - [ ] Neue TUI-Tests werden zuerst rot geschrieben und danach grün.

  **QA Scenarios**:
  ```
  Scenario: Select model and implicitly switch provider
    Tool: Bash
    Steps: Run TestBackend interaction with provider A/model x and provider B/model y; choose y via Ctrl+M and Enter.
    Expected: App provider, active backend, model, and persisted selection all equal provider B/model y.
    Evidence: .sisyphus/evidence/task-4-cross-provider-selection.txt

  Scenario: Cancel settings
    Tool: Bash
    Steps: Open settings, edit a provider value, trigger Cancel, reload Config, inspect active state.
    Expected: Previous runtime/config values remain unchanged and no listing uses the cancelled value.
    Evidence: .sisyphus/evidence/task-4-settings-cancel.txt
  ```

  **Commit**: YES | Message: `feat(tui): select models across providers` | Files: [`crates/jxhn-tui/src/lib.rs`, `crates/jxhn-tui/src/app.rs`, `crates/jxhn-tui/src/model.rs`, `crates/jxhn-tui/src/widgets/selector.rs`]

- [x] 5. End-to-end TDD-/CI-Verifikation und Scope-Regression

  **What to do**: Fehlende Tests für Migration, valid/invalid Restore, Listing-Ausfälle, Ordering, duplicate model IDs, Settings Apply/Cancel, leere Providerzustände und Credential-Safety ergänzen. Danach die vollständigen CI-Kommandos ausführen und Evidence dokumentieren. Diff auf fehlende dynamische Registry/neue Persistenzschicht prüfen.

  **Must NOT do**: Keine Human-only-Abnahme; keine Änderung an unbetroffenen Providerfeatures.

  **Recommended Agent Profile**:
  - Category: `unspecified-high` - Reason: Workspace-weite Failure-Matrix und Regression.
  - Skills: `[]` - vorhandene Testwerkzeuge genügen.
  - Omitted: `playwright` - keine Browser-UI.

  **Parallelization**: Can Parallel: NO | Wave 3 | Blocks: — | Blocked By: 3, 4

  **References**:
  - CI: `.github/workflows/ci.yml:14-18` - Format/Lint/Test/Build-Kommandos.
  - Provider tests: `crates/jxhn-providers/src/lib.rs:631-713` - async/wiremock-Muster.
  - Storage tests: `crates/jxhn-storage/src/lib.rs:267-287` - Roundtrip-Muster.
  - TUI tests: `crates/jxhn-tui/src/lib.rs:299-369` - TestBackend-Muster.

  **Acceptance Criteria**:
  - [ ] `cargo fmt --all --check` erfolgreich.
  - [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings` erfolgreich.
  - [ ] `cargo test --workspace --all-features` erfolgreich.
  - [ ] `cargo build --workspace --release` erfolgreich.
  - [ ] Testausgabe und Fehlerpfade enthalten keinen Credential-Sentinel.
  - [ ] Alle Failure-Szenarien aus Tasks 1–4 sind automatisiert abgedeckt.

  **QA Scenarios**:
  ```
  Scenario: Full workspace regression
    Tool: Bash
    Steps: Run cargo fmt --all --check && cargo clippy --workspace --all-targets --all-features -- -D warnings && cargo test --workspace --all-features && cargo build --workspace --release.
    Expected: Every command exits 0.
    Evidence: .sisyphus/evidence/task-5-ci-regression.txt

  Scenario: Scope and credential audit
    Tool: Bash
    Steps: Inspect git diff for new registry/persistence mechanisms and search test/log output for the credential sentinel.
    Expected: No dynamic registry/new store exists; sentinel is absent.
    Evidence: .sisyphus/evidence/task-5-scope-security.txt
  ```

  **Commit**: YES | Message: `test: cover persistent provider selection` | Files: [`crates/jxhn-storage/src/lib.rs`, `crates/jxhn-providers/src/lib.rs`, `crates/jxhn-tui/src/lib.rs`]

## Final Verification Wave (MANDATORY — after ALL implementation tasks)
> 4 review agents run in PARALLEL. ALL must APPROVE. Present consolidated results to user and get explicit "okay" before completing.
- [ ] F1. Plan Compliance Audit — oracle
- [ ] F2. Code Quality Review — unspecified-high
- [ ] F3. Real Manual QA — unspecified-high
- [ ] F4. Scope Fidelity Check — deep

## Commit Strategy
- Kleine, thematisch getrennte Commits pro TODO; keine Sammeländerung über Storage/Core/CLI/TUI ohne nachvollziehbare Abhängigkeit.
- Vor jedem Commit: betroffene Pakettests; nach Task 5 die vollständige CI-Kommandokette.

## Success Criteria
- Ein bestehender Nutzer kann alte Konfiguration laden, ohne Migration manuell auszuführen.
- Provider werden einmalig in Settings konfiguriert; Cancel verändert nichts.
- Die normale Modellwahl zeigt nur providerübergreifende Modelle und wechselt Provider implizit korrekt.
- Letzte gültige Provider-/Modellauswahl wird über Neustarts restauriert.
- Fehlerhafte oder nicht verfügbare Provider werden sicher ausgeblendet, nicht gelöscht; bei vollständigem Ausfall öffnet Settings.
- Alle Workspace-Checks und automatisierten QA-Szenarien bestehen.
