# LogPeek 0.1

Visor local de solo lectura para logs grandes y archivos de configuración en Windows. Admite varias pestañas, arrastrar y soltar y rutas desde la línea de comandos. Funciona sin telemetría ni conexiones de red propias.

> **Estado del proyecto:** actualmente en pausa en `v0.1.0`.

## Inicio rápido

> **Nota sobre Windows SmartScreen:** los ejecutables de *Releases* no incluyen firma digital comercial, por lo que Windows puede mostrar una advertencia al abrirlos por primera vez (*Más información → Ejecutar de todas formas*). El código fuente completo está disponible en este repositorio si prefieres compilarlo tú mismo.

Desde la raíz del repositorio, con Rust 1.100.1, Visual Studio 2022 Build Tools y el SDK de Windows disponibles en la terminal de desarrollo x64, ejecuta lo siguiente en PowerShell.

```powershell
cargo build --release
.\target\release\logpeek.exe .\Cargo.toml .\README.md
```

El diálogo **Abrir** muestra **Todos los archivos** por defecto. Puedes elegir **Logs y configuración** para limitar la lista. También puedes arrastrar archivos de cualquier extensión, incluidos logs rotados y archivos sin extensión. Activa **Tail** para seguir los cambios de un log en uso.

## Controles

| Acción | Teclas o gesto |
| --- | --- |
| Abrir uno o varios archivos | Ctrl+O |
| Cerrar pestaña | Ctrl+W, × o clic central |
| Buscar | Ctrl+F |
| Siguiente línea coincidente | Enter o F3 |
| Anterior línea coincidente | Mayús+Enter o Mayús+F3 |
| Ir al número de línea original | Ctrl+G |
| Seleccionar una línea o extender la selección | Clic o Mayús+clic |
| Copiar las líneas seleccionadas | Ctrl+C |
| Copiar la ruta completa | Ctrl+Mayús+C |
| Ir al inicio o final | Inicio, Fin, Ctrl+Inicio o Ctrl+Fin |
| Desplazar horizontalmente | Mayús+rueda o barra inferior |
| Activar o desactivar Tail | Alt+T |
| Cerrar búsqueda o diálogo | Esc |

La búsqueda cuenta **líneas** y resalta las coincidencias visibles. **Aa** distingue mayúsculas, `.*` activa expresiones regulares y **Filtrar** oculta las líneas sin coincidencias. Los botones **ERROR**, **WARN**, **INFO** y **DEBUG** incluyen cualquiera de los niveles seleccionados junto con el texto de búsqueda. Al filtrar se conservan los números originales. El filtro **ERROR** incluye `ERR`, `FATAL`, `FAIL` y `FAILED`, **WARN** incluye `WARNING` y **DEBUG** incluye `TRACE`. La copia de un rango filtrado incluye solo sus líneas visibles.

**Sintaxis** activa o desactiva el resaltado. Se reconocen `.log`, `.json`, `.toml`, `.yaml`, `.yml`, `.ini`, `.env`, `.cfg`, `.conf` y `.xml`. En `.txt`, archivos sin extensión y otros formatos desconocidos, el visor detecta los logs por marcas de tiempo o niveles en las líneas visibles. Reconoce los formatos de Steam, los componentes como `UpdatesJob:` y los pares `clave=valor`. Los archivos `.log.1` y otras rotaciones de `.log` conservan el resaltado de log.

## Lectura y rendimiento

- El lector reconoce BOM UTF-8 y UTF-16 LE/BE. Sin BOM usa una muestra inicial de hasta 64 KiB y recurre a Windows-1252 para texto occidental. Las secuencias inválidas se muestran con caracteres de sustitución.
- Si un bloque contiene muchos bytes nulos y el archivo no se reconoce como UTF-16 válido, la barra de estado avisa de un posible binario. En ese caso se muestra el contenido sin resaltado de sintaxis.
- El índice utiliza un desplazamiento de 64 bits por línea. La indexación usa ventanas de 4 MiB y calcula el salto predominante. Un archivo vacío tiene cero líneas y un salto final no genera una fila extra.
- La vista prepara solo las filas de la pantalla y abrevia cada una a un máximo de 4096 bytes del archivo original. La búsqueda y la copia siguen leyendo la línea completa hasta 32 MiB por línea. La barra de estado avisa si se omite alguna. El portapapeles admite selecciones de hasta 100 000 líneas y 32 MiB de texto.
- En Windows, el lector comparte lectura, escritura y borrado. Las vistas mapeadas normales duran lo que tarda la copia de cada bloque. **Tail** usa lecturas por posición para permitir truncados, comprueba tamaño y fecha de modificación cada 450 ms y vuelve a abrir e indexar el archivo cuando cambia. Si hay trabajo pendiente, agrupa los cambios. Al desactivarlo se detiene el observador.
- La selección de adaptador de `wgpu` prioriza OpenGL por hardware y conserva los demás adaptadores compatibles. Para elegir el backend de forma explícita, establece `$env:WGPU_BACKEND = "gl"`, `"vulkan"` o `"dx12"` antes de iniciar el visor.

## Verificación

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Para ver el tiempo de indexación de 100 000 líneas ejecuta `cargo test hundred_thousand_exact_offsets -- --nocapture`. Los archivos de prueba se generan bajo `target\`.

## Otras herramientas de la suite

- [`fastview`](https://github.com/Csar-17/fastview) — visor de imágenes ligero (`glow`).
- [`fastshot`](https://github.com/Csar-17/fastshot) — capturas nativas Win32 con *Pin to screen*.
- [`cleanboot`](https://github.com/Csar-17/cleanboot) — gestor reversible de inicio, tareas y servicios.
- [`linkpull`](https://github.com/Csar-17/linkpull) — descargador de vídeo/audio sobre `yt-dlp` y `ffmpeg`.
