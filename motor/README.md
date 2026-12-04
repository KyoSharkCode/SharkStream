# El motor

El motor de SharkStream es **libobs**, el motor de OBS Studio, compilado sin la interfaz de
OBS (sin Qt). Hace el recorrido completo de la imagen y el sonido: capturar, componer la
escena, codificar, transmitir y grabar.

| | |
| --- | --- |
| Versión | OBS Studio 33.0.3 (`version.txt`) |
| Código | `obs-studio/`, un submódulo de <https://github.com/obsproject/obs-studio> |
| Licencia | GPL versión 2 o posterior (`obs-studio/COPYING`) |

## Reglas

- **`obs-studio/` no se modifica.** Lo propio de SharkStream se escribe fuera, como módulos
  aparte o en la aplicación. Si alguna vez hace falta cambiar algo dentro, el cambio va
  como un parche pequeño y explicado en `parches/`, para poder reaplicarlo al actualizar.
- **La versión está fijada.** Actualizar el motor es una decisión: se cambia el submódulo y
  `version.txt` en el mismo commit y se vuelve a probar.
- **Se trabaja leyendo este código**, el de la versión fijada, no de memoria: las funciones
  del motor cambian entre versiones.

## Qué se compila

`compilar.ps1` configura OBS sin su interfaz y compila solo esto:

| Parte | Módulos |
| --- | --- |
| Núcleo | `libobs`, `libobs-d3d11`, `libobs-winrt` |
| Fuentes | `win-capture` (pantalla, ventana y juego), `win-wasapi` (audio), `win-dshow` (cámaras), `image-source`, `obs-text` |
| Filtros y transiciones | `obs-filters`, `obs-transitions` |
| Codificadores | `obs-nvenc`, `obs-ffmpeg` (AMF y FFmpeg), `obs-qsv11`, `obs-x264` |
| Salidas | `obs-outputs` (RTMP y grabación), `rtmp-services` |
| Navegador | `obs-browser` (con CEF, que descarga la configuración) y `obs-frontend-api` (la pide, pero sin interfaz no hace nada) |

Queda fuera la interfaz de OBS (y los paneles de navegador, que la necesitan), sus
guiones, los VST y el hardware de captura profesional.

## Compilar en Windows

Hace falta Windows de 64 bits, Visual Studio 2026 (con «Desarrollo para el escritorio con
C++», las herramientas MSVC v143 14.44 con su ATL y el SDK de Windows 10.0.26100), CMake 3.28 o posterior, Git y PowerShell 7.

```bash
git submodule update --init --recursive --depth 1
```

```bash
pwsh motor/compilar.ps1
```

El resultado queda en `motor/salida` (no se sube al repositorio): el motor y sus módulos,
las bibliotecas de las que dependen, `lib/obs.lib` para enlazar la aplicación y los textos
legales de OBS.

En GitHub lo hace el flujo «Compilación» (`.github/workflows/build.yml`), que guarda el
motor compilado y solo lo repite cuando cambia algo de esta carpeta.
