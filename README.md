# SharkStream

Aplicación para transmitir en directo y grabar en Windows, pensada para VTubers y creadoras
de contenido. Gratuita y de código abierto. Forma parte de
[SharkTools](https://github.com/KyoSharkCode/SharkTools), la familia de aplicaciones Shark.

> **Descarga:** <https://kyosharkcode.github.io/SharkStream/> (versión temprana, para
> Windows 10 y 11 de 64 bits). Las compilaciones de prueba salen del flujo «Compilación»
> (pestaña *Actions*): la descarga `SharkStream-windows-x64` trae la aplicación lista para
> abrir (`bin\64bit\SharkStream.exe`).

## Qué será

- **Ligera.** Interfaz nativa en Rust (sin navegador embebido), con el mismo aspecto que
  SharkTools y SharkCut.
- **Para VTubers desde el primer día.** El avatar entra por Spout2 sin configurar nada, y
  la aplicación viene ya ajustada para jugar y transmitir a la vez.
- **Horizontal y vertical a la vez.** Una sola escena con dos disposiciones, sin duplicar
  escenas ni fuentes.
- **Fuentes de siempre.** Pantalla, ventana, juego, cámara, imagen, texto y navegador
  (alertas y widgets).
- **Directo y grabación** con el codificador de la tarjeta gráfica (NVENC, AMF o QuickSync).

## Cómo está hecha

SharkStream tiene dos partes:

- **El motor** es [libobs](https://github.com/obsproject/obs-studio), el motor de OBS
  Studio, sin la interfaz de OBS. Captura, compone la escena, codifica y transmite. Está en
  `motor/obs-studio`, fijado en una versión concreta y **sin modificar**; ver
  [`motor/README.md`](motor/README.md).
- **La aplicación** es nuestra: la ventana, las escenas, las funciones propias (Spout2,
  lienzo vertical) y el instalador. Está en `src/` (Rust, con egui) y habla con el motor a
  través de un puente pequeño en C, `motor/puente/puente.c`.

SharkStream es un proyecto independiente. **No forma parte de OBS Studio ni está
respaldado por el OBS Project.**

## Plan

| Etapa | Qué incluye | Estado |
| --- | --- | --- |
| 0. Cimientos | Motor fijado y compilado en GitHub, licencia y créditos | Hecha |
| 1. Primer latido | La aplicación arranca el motor y muestra la pantalla en la vista previa | Hecha |
| 2. Grabar y transmitir | Codificador de GPU, audio, grabación y directo en Twitch, con la cuenta conectada | Hecha (versión 0.1.0) |
| 3. Escenas, fuentes y lienzo vertical | La ventana definitiva; escenas con fuentes de pantalla, ventana, juego, cámara e imagen; una escena, dos disposiciones (horizontal y vertical); mover con el ratón; transiciones (desvanecido y stinger con transparencia); mezclador con pistas y VOD de Twitch; información del directo y actividad; fuente de navegador | En curso: ventana y lienzo vertical hechos (0.1.x); transiciones y fuente web en pruebas |
| 4. Spout2 | Fuente propia para el avatar | Hecha (probada con el avatar de Kyo) |
| 5. Directo vertical y cámara virtual | El directo de los dos lienzos a la vez y una cámara virtual para cada uno | Pendiente |
| 6. Estreno | Instalador y entrada en el catálogo de SharkTools | En curso: instalador desde la 0.1.1 |

## Compilar

Todo se compila solo en GitHub con cada cambio (pestaña *Actions*, flujo «Compilación»):
primero el motor, luego la aplicación enlazada con él, y al final una prueba que arranca
el motor de verdad (`SharkStream.exe --probar-motor`).

En un PC con Windows: primero el motor (ver [`motor/README.md`](motor/README.md)) y después
`cargo build --release`. El ejecutable tiene que quedar en `bin\64bit`, junto a `obs.dll`,
dentro de la estructura del motor (`bin`, `core` y `data`).

Las grabaciones se guardan en MP4 en la carpeta `Vídeos\SharkStream`. Las escenas quedan en
`%APPDATA%\SharkStream\escenas.json`; los ajustes (dispositivos de sonido, calidad del
directo), en `ajustes.json`,
y la sesión de Twitch en `twitch.dat`, en la misma carpeta y protegida con la cuenta de
Windows. Si algo falla al usarla, el detalle queda en `%APPDATA%\SharkStream\registro.txt`.

```bash
git clone --recurse-submodules --shallow-submodules https://github.com/KyoSharkCode/SharkStream
```

## ¿Quién es KyoSumi?

Soy Kyo Sumi, una tiburoncita VTuber 🦈 que hace directos en Twitch y Kick como KyoSumiVT.
No soy desarrolladora: ideo, diseño y pruebo mis aplicaciones, y están hechas con
inteligencia artificial, con la ayuda de Zoe (Claude, de Anthropic). Más sobre la familia
de aplicaciones en [SharkTools](https://github.com/KyoSharkCode/SharkTools).

## Licencia y créditos

El código de SharkStream es software libre bajo la licencia **GPL 3.0** (ver
[`LICENSE`](LICENSE)). El nombre y el logotipo no lo son: ver [`MARCA.md`](MARCA.md).

El motor es obra de Lain Bailey y de las personas que contribuyen a OBS Studio, y se
distribuye bajo la licencia GPL versión 2 o posterior. Sus textos legales están en
`motor/obs-studio/COPYING` y `motor/obs-studio/AUTHORS`, y acompañan a cada copia
compilada del motor.

La fuente web usa el Chromium Embedded Framework (licencia BSD) y tres bibliotecas de Qt
(LGPL 3.0), en las versiones ya compiladas que distribuye el proyecto del motor.
