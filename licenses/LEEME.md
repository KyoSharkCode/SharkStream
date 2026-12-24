# Licencias de los componentes de SharkStream

SharkStream usa estos programas y bibliotecas de otros autores. Se reparten junto al
programa en esta carpeta (`licenses/`), con el texto de cada licencia.

SharkStream es software libre y gratuito bajo la licencia GPL 3.0 (`GPL-3.0.txt`; el archivo
`LICENSE` del repositorio). Su código está en <https://github.com/KyoSharkCode/SharkStream>.
© 2026 KyoSumiVT.

**Marca:** el nombre «SharkStream», el logotipo y el icono (`assets/icons/`) no están
cubiertos por la GPL. Una versión modificada que se reparta debe llevar otro nombre y otro
icono. Ver `MARCA.md` en el repositorio.

## El motor

SharkStream está basada en **libobs**, el motor de OBS Studio, obra de Lain Bailey y de las
personas que contribuyen a OBS Studio. Se usa sin su interfaz y sin modificar. SharkStream
es un proyecto independiente: no forma parte de OBS Studio ni está respaldado por el OBS
Project.

Los textos están en `motor/`.

| Componente | Para qué | Licencia | Texto |
|---|---|---|---|
| libobs y sus módulos (OBS Studio 33.0.3) | Capturar, componer, codificar, grabar y transmitir | GPL 2.0 o posterior | `OBS-GPL-2.0.txt`, `OBS-AUTHORS.txt` |
| FFmpeg 8.1.2 | Grabar, leer videos y codificar | GPL 3.0 (por cómo está compilado) | `FFmpeg.txt`, `GPL-3.0.txt` |
| x264 r3106 | Codificar video con el procesador | GPL 2.0 o posterior | `x264.txt` |
| LAME 3.100 (dentro de FFmpeg) | Audio MP3 | LGPL 2.0 o posterior | `LAME.txt` |
| Qt 6.11.1 (`Qt6Core`, `Qt6Gui`, `Qt6Widgets`) | Lo pide la fuente web | LGPL 3.0 | `Qt-LGPL-3.0.txt`, `GPL-3.0.txt` |
| Chromium Embedded Framework (rama 7871) y Chromium | La fuente web | BSD y otras | `CEF-BSD.txt`, `CEF-creditos.html` |
| pthreads-win32 | Hilos del motor | LGPL 2.1 | `pthreads-win32.txt` |
| SRT 1.5.2, libdatachannel 0.24.2 | Conexiones del motor | MPL 2.0 | `SRT.txt`, `libdatachannel.txt` |
| librist 0.2.7, Mbed TLS 3.6.4, curl 8.12.1 | Conexiones del motor | BSD, Apache 2.0, licencia de curl | `librist.txt`, `MbedTLS.txt`, `curl.txt` |
| libaom, SVT-AV1, libvpx, libtheora | Leer y escribir video | BSD | `libaom.txt`, `SVT-AV1.txt`, `libvpx.txt`, `libtheora.txt` |
| Opus, libvorbis, libogg | Leer y escribir audio | BSD | `Opus.txt`, `libvorbis.txt`, `libogg.txt` |
| RNNoise, SpeexDSP | Filtros de ruido | BSD | `RNNoise.txt`, `SpeexDSP.txt` |
| zlib, libpng, Jansson, uthash, SIMDe, nlohmann-json, json11, BLAKE2, libcaption, LuaJIT | Piezas pequeñas del motor | zlib, libpng, MIT, BSD, CC0 | un archivo por cada una |
| nv-codec-headers, AMF, libvpl, WIL, Detours | Hablar con la tarjeta gráfica y con Windows | MIT | un archivo por cada una |

El instalador incluye además el **Visual C++ Redistributable** de Microsoft, sin modificar y
con su propia licencia, y lo instala solo si el equipo no lo tiene.

## Bibliotecas dentro de `SharkStream.exe`

Las bibliotecas de Rust con las que está hecha la aplicación (egui y eframe para la ventana,
ureq para las conexiones, entre otras) tienen licencias MIT, Apache 2.0 y otras compatibles
con la GPL 3.0. La lista completa, con el texto de cada licencia, se genera al compilar cada
versión: `crates-rust.html`.

## Código fuente del motor

**Junto a cada versión de SharkStream en GitHub Releases**, desde la 0.1.3, se publica
`SharkStream-X.Y.Z-Codigo-fuente-del-motor.tar`, con el código exacto de lo que esa versión
lleva dentro:

| Componente | Origen |
|---|---|
| libobs, sus módulos y sus submódulos | <https://github.com/obsproject/obs-studio> |
| Las instrucciones y los parches con los que se compilan las bibliotecas del motor | <https://github.com/obsproject/obs-deps> |
| FFmpeg | <https://github.com/FFmpeg/FFmpeg> |
| x264 | <https://github.com/mirror/x264> |
| LAME | <https://lame.sourceforge.io> |
| Qt (qtbase) | <https://github.com/qt/qtbase> |

El resto de bibliotecas tienen su código en sus proyectos de origen; las direcciones y las
versiones exactas están en las instrucciones de compilación (`obs-deps`). Entre ellas, SRT
(<https://github.com/Haivision/srt>), libdatachannel
(<https://github.com/paullouisageneau/libdatachannel>) y el Chromium Embedded Framework
(<https://github.com/chromiumembedded/cef>). El de pthreads-win32 va con el del motor.

Si necesitas el código de algún componente de una versión concreta de SharkStream, pídelo en
<https://github.com/KyoSharkCode/SharkStream/issues>.
