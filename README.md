# TOEFL ITP Practice

Programa de escritorio para practicar el TOEFL ITP, hecho en Rust nativo (sin navegador). Usa unos 20-30 MB de RAM y funciona sin internet.

- Simulacro completo y examen por secciones, con los tiempos del examen
- Listening con cuenta regresiva, Structure, Written Expression y lecturas con números de línea
- Repaso de errores a los 1, 3 y 7 días, historial y entrenamiento de puntos débiles
- Shadowing, dictado y reglas gramaticales

## Descargar
Baja el archivo de tu sistema desde la sección **Releases** del repositorio y descomprímelo. El programa y la carpeta `Data` deben quedar juntos.

| Sistema | Archivo | Cómo abrirlo |
|---|---|---|
| Linux | `TOEFL-ITP-linux-x64.tar.gz` | `./toefl-itp` |
| Windows | `TOEFL-ITP-windows-x64.zip` | Doble clic en `toefl-itp.exe` |
| Mac con chip M1 o posterior | `TOEFL-ITP-macos-apple-silicon.tar.gz` | Ver abajo |
| Mac con Intel | `TOEFL-ITP-macos-intel.tar.gz` | Ver abajo |

El programa no está firmado. En Windows puede aparecer "Windows protegió su PC": elige **Más información > Ejecutar de todas formas**. En macOS, ejecuta una vez dentro de la carpeta:

    xattr -dr com.apple.quarantine .
    ./toefl-itp

## Compilar
Los comandos se ejecutan en esta carpeta. La primera compilación descarga las librerías.

CachyOS / Arch:
    sudo pacman -S --needed rust base-devel alsa-lib pkgconf
    cargo build --release
    cp target/release/toefl-itp .

Windows: instala Rust desde https://rustup.rs (acepta las herramientas de C++ que pide) y ejecuta
    cargo build --release
    copy target\release\toefl-itp.exe .

macOS: instala Rust desde https://rustup.rs y ejecuta
    cargo build --release
    cp target/release/toefl-itp .

## Preguntas con formato de examen
- Los archivos `itp_*` son originales: lecturas de unas 300 palabras con números de línea, seis exámenes de Structure, siete de Written Expression y un Listening completo de 50 preguntas con voces sintéticas (Kokoro).
- Los archivos `basico_*` son más sencillos.
- `entrenamiento.json` trae 3 preguntas por cada habilidad de Estructura y Gramática de la guía.
- `Data/habilidades.json` relaciona cada número de habilidad con su sección de la guía.
- "Entrenar mis puntos débiles" usa toda pregunta que tenga habilidad asignada (`"skill": 7`).

## Trampas de Listening
En el Listening `itp_1` cada opción falsa indica su trampa en `traps`. En tus propios audios se deduce de los subtítulos, y por eso aparece como "Posible trampa". Sin subtítulos no se puede saber.

## Reglas gramaticales
`habilidades_1.json` y `habilidades_2.json` traen una oración por cada habilidad de la 20 a la 60. Primero decides si la oración es correcta y después la analizas. El orden cambia cada vez y el tema solo aparece en los resultados y en "Repaso de errores".

## Ritmo
La meta es 37 s por pregunta en Structure y 66 s en Reading. En "Examen por secciones", deja en 0 el tiempo por pregunta para que solo corra el reloj de la sección, como en el examen real.

## Agregar tus exámenes de Listening
Guarda en `Data/Listening/` el audio y un `.json` con el mismo nombre. Mira `itp_1.json` como ejemplo. Los tiempos van en milisegundos:
- `start` y `end`: inicio de la pregunta y final del silencio para responder.
- `voice_end` (opcional): momento en que termina la voz.
- `context_start`: en la primera pregunta de cada conversación o charla, el inicio del audio.
- `_config.min_answer_ms` (opcional): tiempo mínimo para responder. Si el silencio del audio es más corto, el programa espera.

El repositorio no incluye audios ni textos de libros comerciales.

## Audios
- `Data/Practice/Listening/`: `N.json` + `N.mp3` para la práctica.
- `Data/Listening/`: `N.json` + `N.mp3` para el examen.
- `Data/Shadowing/`: audios sueltos, sin JSON.
- Subtítulos opcionales con el mismo nombre (`N.srt` o `N.en.vtt`): los usan Shadowing y Dictado.
- El Dictado necesita esos subtítulos. Para bajarlos de YouTube, en la carpeta del audio:
  `yt-dlp --skip-download --write-subs --write-auto-subs --sub-langs en --convert-subs srt -o 1 "ENLACE"`
- El formato Opus no es compatible; conviértelo con `ffmpeg -i audio.opus audio.mp3`.

Los JSON de antes siguen sirviendo. Las opciones de Listening se mezclan cada vez.

## Progreso
Se guarda en `progreso.json`, fuera de esta carpeta, así que no se pierde al cambiar de versión:
- Linux: `~/.config/toefl-itp/`
- Windows: `%APPDATA%\toefl-itp\`
- macOS: `~/Library/Application Support/toefl-itp/`

Copia ese archivo para hacer un respaldo. Para empezar de cero, bórralo con la app cerrada.

## Código
| Archivo | Contenido |
|---|---|
| `main.rs`, `raster.rs` | Ventana y dibujo por CPU |
| `app.rs`, `theme.rs` | Menú, configuración, resultados y colores |
| `run.rs` | Orden de las secciones |
| `quiz.rs`, `listening.rs`, `rules.rs`, `writing.rs` | Cada tipo de sección |
| `shadow.rs`, `dictation.rs` | Shadowing y dictado |
| `training.rs`, `traps.rs` | Entrenamiento de puntos débiles y trampas |
| `progress.rs`, `history.rs` | Repaso de errores e historial |
| `audio.rs` | Reproducción, velocidad, grabación y detección de frases |
| `guide.rs` | Visor de la guía |
| `data.rs`, `report.rs` | Lectura de JSON y textos para copiar |

Pruebas: `cargo test`

## Publicar una versión
Cada etiqueta `v*` hace que GitHub Actions pruebe, compile para los cuatro sistemas y cree el release:

    git tag v1.4.0
    git push origin v1.4.0
