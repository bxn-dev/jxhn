# Provider

## Ollama

Standard: `http://127.0.0.1:11434`. `GET /api/tags` listet Modelle, `POST /api/chat` streamt NDJSON. Bearer-Auth bleibt ausschließlich im Provideradapter.

## ChatGPT

`rig-core = 0.39.0` stellt Codex-Device-OAuth, Token-Refresh und ChatGPT-Subscription-Streaming bereit. `jxhn auth login chatgpt` startet den Device-Flow; Credentials liegen in `chatgpt-auth.json` im jxhn-Konfigurationsverzeichnis. Nach dem Login lädt jxhn die aktuelle, kontospezifische Auswahl vom Codex-`/models`-Endpoint; ohne Verbindung gilt die dokumentierte Fallback-Liste. `Ctrl+P` wählt den Provider, `Ctrl+M` das Modell.

## llama.cpp

Pin: `b6030`. Offizielle CPU-Release-Archive werden plattformspezifisch geladen, gegen gepinnte SHA-256-Digests geprüft und benutzerlokal entpackt. `llama-server` bindet Loopback; die TUI streamt über `/v1/chat/completions`. Logs liegen unter `runtimes/llama.cpp/b6030/logs/`.
