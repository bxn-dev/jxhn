# jxhn

Rust-2024-Prototyp einer modularen, lokalen Agent Harness auf Rig 0.39 mit Ratatui, Ollama, sicheren Workspace-Tools, SQLite und llama.cpp-Prozessverwaltung.

> **Status:** Ollama-, llama.cpp- und Codex-OAuth-Streaming sind mit der TUI verdrahtet. Lokale GGUF-Modelle starten automatisch eine verwaltete, prüfsummenverifizierte llama.cpp-Runtime.

## Plattformen

Linux, macOS, Windows (Tier-1-Ziel). CI baut alle drei.

## Installation und Start

```bash
cargo build --release
cargo run --release -p jxhn-cli
cargo run -p jxhn-cli -- doctor
```

## ChatGPT-Login

Rig 0.39 führt den Codex-Device-Flow aus und speichert die OAuth-Credentials im jxhn-Konfigurationsverzeichnis:

```bash
cargo run -p jxhn-cli -- auth login chatgpt
cargo run -p jxhn-cli -- auth status
```

Danach im TUI `Ctrl+P` drücken, **Codex OAuth** mit `↑`/`↓` wählen und mit `Enter` bestätigen. Abmelden: `jxhn auth logout chatgpt`.

## Ollama

Config-Pfad anzeigen und `providers.ollama.base_url` bearbeiten:

```bash
cargo run -p jxhn-cli -- config path
cargo run -p jxhn-cli -- provider test ollama
```

Default: `http://127.0.0.1:11434`. Remote-Bearer-Auth ist im Adapter vorhanden, aber noch nicht in TOML/CLI exponiert.

## Lokale GGUF-Modelle / llama.cpp

```bash
cargo run -p jxhn-cli -- model add /absolute/model.gguf
cargo run -p jxhn-cli -- model list
cargo run -p jxhn-cli -- runtime status
cargo run -p jxhn-cli -- runtime install llama-cpp --yes
```

`jxhn` lädt für registrierte GGUF-Modelle die gepinnte offizielle CPU-Binary `b6030`, prüft SHA-256, entpackt sie ins Benutzer-Datenverzeichnis, startet `llama-server` nur auf Loopback und beendet ihn beim TUI-Ende. Unterstützt: Linux x86_64, macOS arm64/x86_64, Windows arm64/x86_64.

## Tastatur

`Ctrl+P` Provider-Menü · `Ctrl+M` Modell-Menü · `↑`/`↓` wählen · `Enter` bestätigen · `Esc` schließen/stoppen · `Shift+Enter` Zeilenumbruch · `Ctrl+T` Toolpanel · `Ctrl+C` beenden.

## Ein Tool in fünf Minuten hinzufügen

```bash
cargo run -p jxhn-cli -- tool new word_count
```

Dann in `crates/jxhn-tools/src/lib.rs`:

1. `mod word_count;` ergänzen.
2. `Tool` für den neuen Typ implementieren (`name`, `description`, `parameters`, `permissions`, `call`).
3. In `ToolRegistry::standard()` mit `registry.register(...)` registrieren.
4. `cargo test -p jxhn-tools`.

Kopierbares Muster: `Echo` in `crates/jxhn-tools/src/lib.rs`.

## Sicherheitsmodell

Workspace-kanonisierte Dateipfade, konservative Permissions, 64-KiB-Ausgabelimit, OS-Keyring, redaktierte Secrets, keine Shell als Tool. Details: [docs/security.md](docs/security.md).

## Entwicklung

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build --workspace --release
```

## Troubleshooting

- Ollama offline: `ollama serve`, URL in Config prüfen.
- Kein Modell: `ollama list`, Modell-ID konfigurieren.
- ChatGPT auth fehlt: offiziellen Codex-Login verwenden.
- llama-server fehlt: offiziellen Release lokal installieren oder in `PATH` legen.
- Terminal beschädigt: `reset` ausführen; der Drop-Guard stellt Raw Mode regulär wieder her.

Architektur und Grenzen: [docs/architecture.md](docs/architecture.md).
