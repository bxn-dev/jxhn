# Sicherheit

- Secrets: OS-Keyring; `Secret` redaktiert `Debug` und `Display`.
- Keine Cookies, Browser-Scraping oder privaten OAuth-Endpunkte.
- Dateiwerkzeuge: kanonisierter Workspace-Sandbox.
- Default-Permissions: read/network/write `ask`, process/dangerous `deny`.
- llama-server bindet standardmäßig ausschließlich `127.0.0.1`.
- Runtime-Löschen verlangt `--yes`; Installation zeigt zuerst Quelle, Version, Pfad und externe Programme.
- Prompts und Toolinhalte werden nicht geloggt.

Der Prototyp besitzt noch keinen Diagnoseexport und keine rotierenden Prozesslogs.
