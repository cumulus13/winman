# Contributing

* `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` must pass (CI runs them on Linux, Windows, macOS).
* New renderer behaviour needs a unit test next to the code; user-visible behaviour needs a case in `tests/cli.rs`.
* Do not shell out to PowerShell; use std/native APIs or plain `cmd`/`sh`.
* Keep docs in sync: README (usage), `docs/FORMATS.md` (supported syntax), `docs/man.1`, `CHANGELOG.md`.
