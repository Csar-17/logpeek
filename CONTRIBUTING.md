# Contribuir a LogPeek

¡Gracias por tu interés en contribuir! Este proyecto sigue un flujo estándar con Cargo.

## Compilación y verificación local

```powershell
cargo check
cargo build
cargo test
```

## Formato y calidad de código

Antes de enviar cambios, verifica el formato y ejecuta Clippy sin advertencias:

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

Si `cargo fmt --check` reporta diferencias, formatéalo con:

```powershell
cargo fmt
```

## Reglas para Pull Requests

1. Crea una rama descriptiva desde `main` (`feat/...`, `fix/...`, `perf/...`).
2. Mantén los cambios enfocados en un único objetivo por PR.
3. Asegúrate de que `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` y `cargo test` pasen en local.
4. Incluye notas sobre pruebas realizadas con archivos grandes cuando aplique.
