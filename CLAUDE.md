# SharkStream

Aplicación de streaming y grabación para Windows, de la familia SharkTools de KyoSumiVT.
Kyo no es programadora: decide, diseña y prueba en su PC; el código lo escribe Claude.
El plan por etapas y su estado están en `README.md`.

## Decisiones tomadas

- **Motor:** libobs (OBS Studio 33.0.3) como submódulo en `motor/obs-studio`, sin la
  interfaz de OBS. No se modifica; ver las reglas en `motor/README.md`. A largo plazo se
  podrán sustituir piezas por propias.
- **Aplicación:** nativa, en Rust con egui/eframe, como SharkTools. Sin navegador embebido
  para la interfaz.
- **Aspecto:** el mismo que SharkTools y SharkCut. Los valores se copian de `src/theme.rs`
  de SharkTools.
- **Funciones propias, no plugins ajenos:** lo que en OBS es un plugin de terceros (Spout2,
  lienzo vertical…) aquí se escribe desde cero. No se copia ni se traduce código de otros.
- **Captura de juego:** se incluye la del motor (inyección). Falta probar cómo se lleva con
  los anti-cheat compilada por nosotras.
- **Obligatorio:** fuente de navegador y Spout2.
- **Twitch es la plataforma base**, con integración nativa (cuenta, chat, título) desde
  que haya directo. Sin servidor propio ni base de datos: la aplicación habla con Twitch
  desde el PC de cada persona. Kick y las demás, después.
- **Licencia:** GPL-3.0, con política de marca aparte (`MARCA.md`).

## Reglas

- **Nada hacia OBS.** Su política exige que todo lo que se les envíe (código, issues,
  comentarios) esté escrito por humanos. No redactar reportes ni parches para ellos.
- **Su marca fuera.** Ni «OBS» ni su logo en el nombre, la interfaz o la imagen de la
  aplicación; solo en créditos y licencias.
- **Leer el código del motor antes de usarlo.** Las funciones de libobs se consultan en
  `motor/obs-studio` (la versión fijada), no de memoria.
- **Compilar y probar.** El motor y la aplicación solo se compilan en Windows: lo hace
  GitHub Actions (`.github/workflows/build.yml`) y Kyo prueba el resultado en su PC
  (RTX 5070, así que NVENC primero).

## Cómo se habla con el motor

- Solo `motor/puente/puente.c` incluye las cabeceras de libobs; Rust llama a sus funciones
  `ss_…` (declaradas en `src/engine.rs`). Lo nuevo del motor se añade ahí.
- Los módulos se cargan uno a uno (`obs_open_module` + `obs_init_module`): el cargador de
  OBS 33 (`obs_load_core_modules`) se detiene en el primero que falte de su lista completa,
  y `obs_load_all_modules` ya no hace nada. La lista está en `puente.c` y debe coincidir
  con la de `motor/compilar.ps1`.
- El motor busca sus datos en `../../data/libobs` desde el directorio de trabajo: la
  aplicación se coloca en `bin\64bit` y cambia a esa carpeta al arrancar.
- Las escenas pertenecen a un lienzo, que guarda su propia referencia: al cerrar hay que
  retirarlas (`obs_source_remove`) antes de soltarlas.
- La vista previa es una ventana hija sobre la que dibuja el motor (`src/preview.rs`); la
  interfaz no puede pintar encima de ella.
- Canales de salida del motor: 0 la imagen (la escena), 1 el sonido del equipo y 2 el
  micrófono (`wasapi_output_capture` / `wasapi_input_capture`, con el dispositivo de Ajustes).
  Todo lo que suena va a la mezcla 0, la que oyen la grabación y el directo.
- Codificador de video: el primero disponible de `obs_nvenc_h264_tex`, `h264_texture_amf`,
  `obs_qsv11_v2` y `obs_x264` (los de GPU solo se registran si la tarjeta está y funciona).
- Grabación: salida `ffmpeg_muxer` (el proceso `obs-ffmpeg-mux`) en MP4 fragmentado, que
  sigue siendo legible si se corta; CQP 20 o CRF 20, fotograma clave cada 2 s y AAC a
  192 kbps. No `mp4_output`: avisa de que paró antes de terminar de escribir el archivo.
  Sus codificadores y su salida se crean en la primera grabación y se reutilizan. Al cerrar la ventana durante una
  grabación o un directo, primero terminan (y la grabación se guarda).
- Directo: salida `rtmp_output` con el servicio `rtmp_common` «Twitch», servidor `auto`
  (el más cercano, que elige Twitch). CBR a la calidad elegida (6000 kbps por omisión),
  fotograma clave cada 2 s, AAC a 160 kbps y reconexión automática (25 intentos cada
  2 s). Codificadores propios, aparte de los de la grabación.
- Dispositivos de sonido: se eligen en Ajustes. Las listas salen de las propiedades de
  las propias fuentes (`ss_list`). Vacío significa «el de Windows».
- Escenas y capas: la descripción guardada es `src/scenes.rs` (`escenas.json`); el
  escenario (`src/stage.rs`) las construye en el motor y aplica cada cambio a las dos
  cosas a la vez. En el motor, las escenas van en el lienzo principal (`obs_canvas_scene_create`, como
  pide OBS 33) y las fuentes de las capas son privadas (`obs_source_create_private`). Rust guarda una
  referencia a cada capa (`obs_sceneitem_addref`) y la devuelve antes de cerrar el motor.
  En la lista, la primera capa es la de delante; el motor cuenta desde la de atrás.
- Tipos de capa: pantalla (`monitor_capture`), ventana (`window_capture`), juego
  (`game_capture`), cámara (`dshow_input`) e imagen (`image_source`). Las opciones de
  cada una salen de las propiedades de su fuente (`ss_layer_options`).
- Colocación: cada capa va en una caja centrada en (x, y) de `size` veces el lienzo, con
  la imagen encajada sin deformarse (`OBS_BOUNDS_SCALE_INNER`). Mover con el ratón en la
  vista previa (etapa 3.2) cambiará esos mismos valores.
- `SharkStream.exe --probar-motor` arranca el motor sin ventana, monta una escena con una
  capa de cada tipo (sin guardar nada), graba tres segundos y falla si el archivo no
  queda escrito o si el registro tiene algún error; lo ejecuta el
  flujo de GitHub (allí no hay GPU: graba con x264). Aquí (Linux) solo se puede comprobar
  con `cargo test` y `cargo check --target x86_64-pc-windows-gnu`.
- Pendiente para el instalador: el motor necesita el Visual C++ Redistributable.
- La ventana está en `src/app/`: `mod.rs` (vista previa, medidores y grabación),
  `live.rs` (directo y cuenta), `scenes_panel.rs` (escenas y capas, a la derecha) y
  `settings_page.rs` (Ajustes). Los ajustes ocupan el
  sitio de la vista previa, que se oculta: es una ventana aparte y los taparía.

## Twitch

- Client ID público de la aplicación registrada por Kyo: `CLIENT_ID` en `src/twitch.rs`.
  Es un cliente público (sin secreto), así que se conecta con el flujo de código de
  dispositivo (`id.twitch.tv/oauth2/device` y `/token`), y se renueva con el
  `refresh_token` sin secreto.
- Permisos pedidos: `channel:read:stream_key`, `channel:manage:broadcast`,
  `user:read:chat` y `user:write:chat` (estos tres para el título y el chat de etapas
  siguientes, sin volver a pedir permiso).
- La sesión se guarda en `twitch.dat`, cifrada con DPAPI (`src/secret.rs`). Ni los tokens
  ni la clave de transmisión se escriben nunca en el registro.
- Todo lo de red va en hilos propios (`ureq`); la ventana recoge los resultados con
  `Twitch::events()` en cada fotograma.
- En este entorno no se puede leer `dev.twitch.tv`: lo de la API se comprobó por búsqueda
  y se programó a la defensiva. Si Twitch responde algo inesperado, sale en el registro.

## Versiones

- 0.1.0: etapas 0, 1 y 2, en el commit `24c2339`. Mientras se trabaja en la siguiente, la
  versión es `0.2.0-dev`.

## Convenciones (las de SharkTools)

- Documentación, textos de la interfaz, nombres de carpetas y flujos, en español.
- Textos de la interfaz en español e inglés.
- Versiones en GitHub Releases con etiqueta `vX.Y.Z` e instalador de Inno Setup
  `…-Setup.exe`, para que SharkTools pueda instalarla desde su catálogo.
