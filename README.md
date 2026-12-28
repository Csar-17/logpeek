# LogPeek

Visor ultrarrápido de archivos de configuración y logs gigantes para Windows escrito en Rust.

## Estado actual

**Esqueleto inicial:** el repositorio contiene únicamente la estructura base de módulos (`io`, `index`, `highlight`, `ui`), pruebas marcador y configuración de Cargo/CI. La implementación funcional está pendiente.

## Compilación con Cargo

```powershell
# Verificación rápida
cargo check

# Compilación de desarrollo
cargo build

# Compilación optimizada (LTO, codegen-units = 1, strip)
cargo build --release

# Ejecutar pruebas
cargo test
```

## Assets pendientes

La carpeta `assets/` contiene por ahora un marcador `.gitkeep`. Los recursos gráficos finales (`icon.ico`, `demo.gif`) se incorporarán más adelante.
