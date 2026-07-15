# Tools

`jxhn-tools` enthält `echo`, `list_files`, `read_file`. Dateipfade werden kanonisiert und müssen unterhalb des Workspace-Roots bleiben; Symlink-Ausbrüche werden abgewiesen. `filesystem.read` ist standardmäßig `ask`, daher muss die Anwendung vor dem Aufruf temporär `allow` setzen.

```bash
cargo run -p jxhn-cli -- tool list
cargo run -p jxhn-cli -- tool new my_tool
```

Ein Tool implementiert `jxhn_core::Tool`, liefert ein `schemars`-Schema und deklariert Permissions. Ausgabe wird auf 64 KiB begrenzt.
