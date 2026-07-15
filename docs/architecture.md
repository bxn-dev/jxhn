# Architektur

```text
TUI → Actions/Events → ChatBackend → Rig/provider HTTP
                   ↘ ToolRegistry → PermissionSet
                   ↘ SQLite/config/keyring
```

Provider-spezifische Typen bleiben in `jxhn-providers`. `ChatBackend` und `AgentEvent` bilden die dynamische Grenze. Die TUI startet Provider-Streams als Tokio-Tasks, verarbeitet Deltas über einen Channel und bricht mit `Esc` über `CancellationToken` ab.

## Prototypgrenzen

Ollama und llama.cpp streamen per HTTP-Adapter. Codex OAuth nutzt Rigs Device-Flow, Token-Refresh und ChatGPT-Responses-Stream; die TUI wechselt Backends mit `Ctrl+P`.
