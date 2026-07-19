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

## OpenAI

Beim Erststart öffnet sich die Provider-Einrichtung. Später: `Ctrl+P`.

**API-Key:** **OpenAI — API key** wählen, API-Basis-URL und Key eingeben. Standard: `https://api.openai.com/v1`. Modelle kommen aus `/models`; bei einem temporären Listenfehler bleibt ein eingebauter GPT-Katalog wählbar.

**ChatGPT Plus/Pro:** Browser-PKCE oder Device-Code wählen. Browser-Login öffnet `auth.openai.com` und empfängt den Callback ausschließlich auf `127.0.0.1:1455`. Device-Login eignet sich für Headless-Systeme. Token-Refresh übernimmt Rig 0.39.

CLI-Kompatibilität:

```bash
cargo run -p jxhn-cli -- auth login chatgpt
cargo run -p jxhn-cli -- auth status
```

## Ollama

In der TUI **Ollama — server** wählen, Basis-URL und optionalen API-Key eingeben. Lokal: `http://127.0.0.1:11434` mit leerem Key. Ollama Cloud: `https://ollama.com/api` mit Key. Beide nutzen die native Ollama-API; Bearer-Auth wird nur bei nichtleerem Key gesendet.

## Lokale GGUF-Modelle / llama.cpp

```bash
cargo run -p jxhn-cli -- model add /absolute/model.gguf
cargo run -p jxhn-cli -- model list
cargo run -p jxhn-cli -- runtime status
cargo run -p jxhn-cli -- runtime install llama-cpp --yes
```

`jxhn` lädt für registrierte GGUF-Modelle die gepinnte offizielle CPU-Binary `b6030`, prüft SHA-256, entpackt sie ins Benutzer-Datenverzeichnis, startet `llama-server` nur auf Loopback und beendet ihn beim TUI-Ende. Unterstützt: Linux x86_64, macOS arm64/x86_64, Windows arm64/x86_64.

## Tastatur

`Ctrl+P` Provider einrichten · `Ctrl+M` Modell wählen · `↑`/`↓` wählen · `Enter` bestätigen · `Esc` schließen/stoppen · `Shift+Enter` Zeilenumbruch · `Ctrl+T` Toolpanel · `Ctrl+C` beenden.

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

- Ollama offline: `ollama serve`, danach URL über `Ctrl+P` prüfen.
- Ollama Cloud 401: `https://ollama.com/api` und gültigen API-Key konfigurieren.
- Kein Modell: Server-Modellliste prüfen; Modell danach mit `Ctrl+M` wählen.
- ChatGPT auth fehlt: `Ctrl+P` → Browser- oder Device-Login.
- OpenAI API 401: API-Key und Basis-URL über `Ctrl+P` neu setzen.
- llama-server fehlt: offiziellen Release lokal installieren oder in `PATH` legen.
- Terminal beschädigt: `reset` ausführen; der Drop-Guard stellt Raw Mode regulär wieder her.

Architektur und Grenzen: [docs/architecture.md](docs/architecture.md).
