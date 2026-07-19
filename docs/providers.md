# Provider

Alle Provider werden beim Erststart oder später mit `Ctrl+P` in der TUI eingerichtet. `Ctrl+M` wählt providerübergreifend ein Modell.

## OpenAI API

Die TUI fragt nach API-Basis-URL (Standard `https://api.openai.com/v1`) und API-Key. `/models` liefert die verfügbare GPT-/o-Serie; ein kleiner eingebauter Katalog hält die Modellauswahl bei temporären Listenfehlern verfügbar. Chat läuft als Streaming über `/chat/completions`.

## ChatGPT Plus/Pro

Browser-PKCE entspricht dem pi-Flow: `auth.openai.com`, Loopback-Callback `127.0.0.1:1455`, State-Prüfung, PKCE-S256 und Refresh-Token. Alternativ nutzt Device-Code den Rig-0.39-Flow für Headless-Systeme. Credentials liegen mit Modus `0600` in `chatgpt-auth.json`; Rig erneuert abgelaufene Tokens.

## Ollama

Die TUI fragt Basis-URL und optionalen API-Key ab. Lokal gilt `http://127.0.0.1:11434` ohne Auth. Direkter Ollama-Cloud-Zugriff nutzt `https://ollama.com/api` mit Bearer-Key. Der Adapter normalisiert beide URL-Formen: lokal `GET /api/tags`, Cloud `GET /tags` relativ zur API-Basis; Chat streamt entsprechend über `POST /api/chat` beziehungsweise `POST /chat` als NDJSON.

## llama.cpp

Pin: `b6030`. Offizielle CPU-Release-Archive werden plattformspezifisch geladen, gegen gepinnte SHA-256-Digests geprüft und benutzerlokal entpackt. `llama-server` bindet Loopback; die TUI streamt über `/v1/chat/completions`. Logs liegen unter `runtimes/llama.cpp/b6030/logs/`.
