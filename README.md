# SharkStream

Para transmitir en directo y grabar en Windows, pensada para VTubers: horizontal y vertical a
la vez, con tu avatar y tus overlays en una sola escena. Gratuita y de código abierto,
escrita en Rust (la ventana es nativa, sin navegador embebido). Está en acceso anticipado.

**[Descargar SharkStream](https://kyosharkcode.github.io/SharkStream/)** ·
[Todas las versiones](https://github.com/KyoSharkCode/SharkStream/releases) ·
[Reportar un error o proponer una idea](https://github.com/KyoSharkCode/SharkStream/issues)

## Qué hace

- **Horizontal y vertical a la vez.** Una sola lista de escenas y de fuentes: cada fuente se
  enciende en el lienzo horizontal, en el vertical o en los dos, y tiene su propio sitio en
  cada uno. Al cambiar de escena cambian los dos.
- **Tu avatar por Spout2.** Llega directo desde tu programa de avatar por la tarjeta gráfica,
  con fondo transparente y sin capturar ventanas.
- **Fuentes.** Pantalla, ventana, juego, cámara, imagen y web, para tus alertas, chat y metas.
- **Tus escenas, contigo.** Importa el archivo de escenas de otros programas de streaming y
  exporta las tuyas, con los enlaces de tus fuentes web o sin ellos. La misma fuente puede
  estar en varias escenas, con un sitio distinto en cada una.
- **Tu avatar, sin fondo.** Graba una sola fuente con su transparencia en un archivo `.mov`, hasta en
  4K, lista para tu editor de video. También mientras transmites.
- **Modo Grabación.** Con un solo botón, el lienzo en un video y tu avatar sin fondo en otro, desde la
  misma imagen, y cada sonido también en su propia pista. Con sus escenas y sus ajustes, aparte de los
  del directo.
- **Fotos sin fondo.** Tu avatar en un PNG transparente, con tres segundos para posar si los quieres.
- **Colecciones de escenas.** Las de tus directos, las de tus videos y las de tus colaboraciones, cada una
  por su lado, y una escena se copia de una a otra.
- **Varios enlaces en una sola fuente.** Cada overlay puede llevar un enlace para el lienzo
  horizontal y otro para el vertical, y tus widgets caben en un grupo que es una sola fila: se mueve,
  se oculta y se bloquea junto, y cada uno se ajusta por separado.
- **Contorno y brillo.** Un borde del color y el grosor que quieras y una luz alrededor de tu
  avatar, de una imagen o de una página, sin instalar nada aparte.
- **Edición con el ratón.** Mueve, cambia el tamaño, recorta, gira y voltea cada fuente en su
  vista previa, con imán a los bordes y al centro.
- **Transiciones.** Corte, desvanecido o stinger: un video con transparencia que pasa por
  encima mientras cambia la escena, distinto para cada lienzo si quieres.
- **Twitch integrado.** Conectas tu cuenta con un código y transmites sin copiar la clave.
  Cambias el título, la categoría y las etiquetas desde la app, y ves al momento tus
  seguidores, suscripciones, bits, raids y canjes. La sesión se guarda cifrada con tu cuenta
  de Windows.
- **Plugin para Stream Deck.** Escenas, directo, grabación, sonido, fuentes y la información
  del directo desde sus botones, que muestran lo que pasa en la app. Se instala desde Ajustes.
- **Graba y transmite con la tarjeta gráfica** (NVENC, AMF o QuickSync) o, si no hay, con el
  procesador, en 1080p o en 2K (las grabaciones, también en 4K). Las grabaciones son MP4 que siguen siendo legibles si el equipo se apaga a
  mitad, y van a la carpeta `SharkStream` de tus videos.
- **En español y en inglés:** sigue el idioma de Windows o el que elijas en Ajustes.

Por ahora el directo es del lienzo horizontal; el vertical se puede grabar. Lo que viene
después está en el [plan](docs/PLAN.md).

## Requisitos e instalación

Windows 10 u 11 de 64 bits y una tarjeta gráfica compatible con Direct3D 11. Descarga
`SharkStream-X.Y.Z-Setup.exe` y ejecútalo; no pide permisos de administrador, salvo si a tu
equipo le falta el Visual C++ Redistributable de Microsoft, que va dentro y se instala
entonces. Si Windows avisa («Windows protegió tu PC»), pulsa **Más información → Ejecutar de
todas formas**: aún no tiene firma digital.

## ¿Quién es KyoSumi?

Soy Kyo Sumi, una tiburoncita VTuber 🦈 que hace directos en Twitch y Kick como KyoSumiVT,
además de videos para YouTube y TikTok. En mis streams hay de todo: League of Legends,
Zenless Zone Zero, partidas multijugador con la comunidad y los lanzamientos del momento.

Fuera de cámara creo videojuegos y herramientas. Casi todas mis apps nacieron de algo que yo
misma necesitaba como creadora de contenido y que no encontraba como quería, así que me puse
a hacerlas. No soy desarrolladora: las ideo, las diseño y las pruebo, y están hechas con
inteligencia artificial, con la ayuda de Zoe (Claude, de Anthropic). Así nació SharkTools,
una familia de apps creadas con cariño para que crear sea más fácil, más rápido y más
divertido.

Cada app se puede descargar por separado o todas juntas en la suite SharkTools. El código es
abierto: puedes revisarlo y, si algo falla, contármelo en un *issue*. Si quieres saludarme,
me encuentras en directo como KyoSumiVT. ¡Bienvenid@ a la manada! 💙

## Privacidad

No recoge datos: no hay publicidad ni telemetría, y no pasa por ningún servidor nuestro. Se
conecta a Twitch para tu cuenta, tus directos y la actividad de tu canal, a las páginas que añadas como fuente y a
GitHub para saber si hay una versión nueva. Tus escenas, tus ajustes y tu sesión (cifrada) se guardan en `%APPDATA%\KyoSumiVT\SharkStream`.
Todos los detalles, en la [política de privacidad](PRIVACIDAD.md).

¿Has encontrado un error o tienes una idea? Mira cómo contarlo en
[CONTRIBUTING.md](CONTRIBUTING.md).

## Desarrollo

- Cómo está hecha y las reglas para las sesiones de desarrollo: [CLAUDE.md](CLAUDE.md)
- El motor y cómo se compila: [motor/README.md](motor/README.md)
- El plan por etapas: [docs/PLAN.md](docs/PLAN.md)
- Firma del código: [docs/FIRMA.md](docs/FIRMA.md)
- No se aceptan contribuciones de código, pero los reportes y las ideas ayudan muchísimo:
  ver [CONTRIBUTING.md](CONTRIBUTING.md).

SharkStream tiene dos partes: la aplicación (`src/`, en Rust con egui), que es nuestra, y el
motor (`motor/obs-studio`), un submódulo que se usa sin modificar. Hablan a través de un
puente pequeño en C, `motor/puente/`. El plugin de Stream Deck está en `streamdeck/` (JavaScript,
sin bibliotecas) y habla con la aplicación dentro del propio equipo.

```bash
git clone --recurse-submodules --shallow-submodules https://github.com/KyoSharkCode/SharkStream
```

```bash
cargo test
```

```bash
node --test "streamdeck/pruebas/*.test.mjs"
```

La aplicación solo se compila en Windows, con el motor ya compilado: `cargo build --release`.
El ejecutable va en `bin\64bit`, dentro de la carpeta del motor. GitHub lo hace con cada
cambio (flujo «Compilación»), y termina con una prueba que arranca el motor de verdad
(`SharkStream.exe --probar-motor`): la descarga `SharkStream-windows-x64` trae la aplicación
lista para abrir.

- La página de descarga está en `web/` y se publica sola en GitHub Pages al cambiarla en
  `main`.
- El icono se genera con `python3 tools/icono/generar_icono.py` (necesita Pillow).

### Publicar una versión

1. Sube la versión en `Cargo.toml` (sin `-dev`) y escribe `docs/novedades/X.Y.Z.md`.
2. Crea la etiqueta `vX.Y.Z`. La integración continua compila, crea el instalador y el `.zip`
   y publica la versión en GitHub Releases, con el código fuente del motor.

## Licencia

SharkStream es software libre bajo la licencia GPL 3.0 (ver [LICENSE](LICENSE)). El nombre
«SharkStream», el logotipo y el icono **no** están cubiertos por la GPL: ver
[MARCA.md](MARCA.md). El motor y los demás componentes de otros autores, sus créditos y dónde
está su código fuente, en [licenses/LEEME.md](licenses/LEEME.md).
