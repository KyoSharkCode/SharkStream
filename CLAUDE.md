# SharkStream

Aplicación de streaming y grabación para Windows, de la familia SharkTools de KyoSumiVT.
Kyo no es programadora: decide, diseña y prueba en su PC; el código lo escribe Claude.
El plan por etapas y su estado están en `docs/PLAN.md`.

Manda la familia: las reglas comunes están en las skills `sharktools-familia` y
`sharktools-diseno`. Si algo de aquí las contradice, ganan ellas y se corrige esto.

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
- **La ventana** sigue la maqueta que Kyo aprobó (la v2, en su lienzo de diseño:
  <https://claude.ai/artifact/8WxBv36MdCFbJu1DRjRqrF>): a la izquierda, escenas y fuentes;
  en el centro, la vista previa horizontal y la vertical lado a lado, y debajo el
  mezclador y (bajo la vertical) la actividad de Twitch; a la derecha, la información del
  directo y la fuente elegida; abajo, ajustes, rendimiento, cámara virtual (H/V), grabar
  (un lienzo a elegir) y el directo (los dos lienzos a la vez). Su distribución viene de
  la que Kyo usa en OBS.
- **Una escena, dos disposiciones:** una sola lista de escenas y de fuentes; cada fuente
  se enciende en el lienzo horizontal (H), en el vertical (V) o en los dos, y tiene su
  propio sitio en cada uno. Cambiar de escena cambia los dos lienzos.

## Reglas

- **Nada hacia OBS.** Su política exige que todo lo que se les envíe (código, issues,
  comentarios) esté escrito por humanos. No redactar reportes ni parches para ellos.
- **Su marca fuera.** Ni «OBS» ni su logo en el nombre, la interfaz o la imagen de la
  aplicación; solo en `MARCA.md`, en `licenses/` y en «Acerca de», y ahí como «basada en
  libobs, el motor de OBS Studio». Tampoco se nombran otros programas en la interfaz, la web
  ni las novedades: se describe lo que hacen.
- **Leer el código del motor antes de usarlo.** Las funciones de libobs se consultan en
  `motor/obs-studio` (la versión fijada), no de memoria.
- **Compilar y probar.** El motor y la aplicación solo se compilan en Windows: lo hace
  GitHub Actions (`.github/workflows/build.yml`) y Kyo prueba el resultado en su PC
  (RTX 5070, así que NVENC primero).

## Cómo se habla con el motor

- Solo los `.c` de `motor/puente/` incluyen las cabeceras de libobs; Rust llama a sus funciones
  `ss_…` (declaradas en `src/engine.rs`). Lo nuevo del motor se añade ahí.
- El puente solo se enlaza con `obs.lib` y con el FFmpeg del motor (`avcodec`, `avformat`,
  `avutil`; sus cabeceras y bibliotecas las copia `compilar.ps1` a `motor/salida`): puede usar lo que exporta libobs y lo que es
  `static inline` en sus cabeceras (`os_atomic_…`), pero no `pthread_…` (está en
  `w32-pthreads.dll`, que no se enlaza). Aquí la sintaxis se comprueba con
  `x86_64-w64-mingw32-gcc -fsyntax-only`, que no detecta eso: solo lo ve el enlace en GitHub.
- Los módulos se cargan uno a uno (`obs_open_module` + `obs_init_module`): el cargador de
  OBS 33 (`obs_load_core_modules`) se detiene en el primero que falte de su lista completa,
  y `obs_load_all_modules` ya no hace nada. La lista está en `puente.c` y debe coincidir
  con la de `motor/compilar.ps1`.
- El motor busca sus datos en `../../data/libobs` desde el directorio de trabajo: la
  aplicación se coloca en `bin\64bit` y cambia a esa carpeta al arrancar.
- Las escenas pertenecen a un lienzo, que guarda su propia referencia: al cerrar hay que
  retirarlas (`obs_source_remove`) antes de soltarlas.
- Las vistas previas son imágenes de la interfaz, por debajo de todo lo demás (menús y
  desplegables se abren encima). El puente lee cada lienzo en un callback del motor
  (`obs_add_main_rendered_callback`, que el motor llama una vez por cada imagen que compone; se atiende una por fotograma): lo dibuja al tamaño
  pedido (`ss_preview_request`) en un `gs_texrender` y lo copia a la memoria con dos
  `gs_stagesurface` (se lee la del fotograma anterior, para no esperar a la tarjeta). La
  ventana lo recoge con `ss_preview_frame` (un candado de giro con `os_atomic_…`) y lo pinta
  como textura de egui (`src/app/mod.rs`, `paint_canvas`). Tamaño 0 × 0 = no leer.
- Canales de salida del motor: 0 la imagen (la escena), 1 el sonido del equipo y 2 el
  micrófono (`wasapi_output_capture` / `wasapi_input_capture`, con el dispositivo de Ajustes).
  Todo lo que suena va a la mezcla 0, la que oyen la grabación y el directo; además, el micrófono va
  solo en la 1 y el sonido del equipo (con lo que suene dentro de las escenas) en la 2. Con «Cada
  sonido en su pista», la grabación lleva las tres (`recording_audio` en `puente.c`), con su nombre.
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
- Resolución (`Resolution` en `src/settings.rs`): 1080p o 2K, por separado para la grabación y el
  directo; la grabación, también en 4K. Los lienzos miden lo que la mayor de las dos (`canvas_resolution`, `engine::canvas_size`);
  la que es menor se reduce en la tarjeta (`give_picture` en el puente). Se cambia sin reiniciar
  el motor (`ss_canvas_resize`, con el hilo del sonido detenido en `hold_sound`: `obs_reset_video`
  destruye un candado que ese hilo usa, y sin eso el programa se cerraba o la grabación no terminaba), nunca durante una grabación o un directo, y después hay que
  recolocar las capas (`Stage::place_all`). Los codificadores se crean de nuevo si cambia su
  imagen: uno ya iniciado no la acepta. El directo va por RTMP en H.264; el 2K oficial de Twitch
  es con su emisión mejorada, que está por hacer.
- Lienzos: el horizontal es el lienzo principal del motor (de 1920 × 1080 a 3840 × 2160, el que
  mezcla el sonido); el vertical (lo mismo, de pie) lo crea el puente con `obs_canvas_create`
  (nunca `_private`: `obs_reset_video` se olvida de los privados y puede borrar el horizontal en su
  lugar; `ACTIVATE | SCENE_REF`, sin `MIX_AUDIO`, para no mezclar el sonido dos veces). Cada
  vista previa dibuja su lienzo (`obs_render_canvas_texture_src_color_only` para el
  vertical). La grabación toma el vídeo del lienzo elegido (`obs_canvas_get_video`); el
  directo, por ahora, solo el horizontal.
- Colecciones (`src/collections.rs`, `src/app/collections.rs`): cada una es un archivo de escenas; la de
  siempre es `escenas.json` y las demás van en `colecciones\`, con sus nombres en `colecciones.json`. Los
  ajustes recuerdan el archivo, que no cambia nunca. Cambiar de colección suelta el escenario entero y
  monta otro (`show_collection`), nunca durante una grabación o un directo. Eliminar una aparta su
  archivo, no lo borra.
- Modos (`Mode` y `Studio` en `src/settings.rs`, `src/app/studio.rs`): Directo y Grabación, cada uno con
  su colección, su resolución, su lienzo y sus pistas. Lo que depende del modo se lee y se cambia con
  `recording_resolution`, `recording_canvas`, `recording_tracks` y `collection`, no con los campos. En
  Grabación, los lienzos miden lo que la grabación y no se puede transmitir.
- Lienzo y avatar a la vez: primero empieza el `.mov` (`follow`), que guarda en memoria sus primeras
  imágenes ya codificadas; cuando se sabe cuándo fue la primera del otro video (`ss_recording_began`, de
  su primer paquete), descarta las anteriores (`ss_mov_begin`). El motor no empieza el video hasta que
  llega el sonido, así que no basta con pulsar los dos a la vez.
- Fotos (`ss_photo` en `sin_fondo.c`, `src/photo.rs`): el mismo dibujo que el `.mov`, una vez, en el hilo
  gráfico del motor, y un PNG que se escribe en otro hilo. Van a `Imágenes\SharkStream`.
- Escenas y fuentes: la descripción guardada es `src/scenes.rs` (una colección); el
  escenario (`src/stage.rs`) las construye en el motor y aplica cada cambio a las dos
  cosas a la vez. Cada escena son dos escenas del motor, una en cada lienzo
  (`obs_canvas_scene_create`); cada fuente es una sola fuente privada
  (`obs_source_create_private`) metida en las dos, con una capa en cada lienzo (su
  visibilidad y su sitio). Rust guarda una referencia a cada fuente y a cada capa
  (`obs_sceneitem_addref`) y las devuelve antes de cerrar el motor. En la lista, la
  primera fuente es la de delante; el motor cuenta desde la de atrás. Las escenas
  guardadas antes del lienzo vertical se leen igual: sus fuentes quedan solo en H.
- Una fuente en varias escenas (`Layer::shared`): las capas con el mismo número, distinto de 0, son
  una sola fuente del motor (`ss_source_share`, una referencia por escena). En el archivo, cada una
  repite el nombre y los ajustes; `Collection::fixed` las iguala al leer, y `Stage` cambia todas a la
  vez (`for_each_sharing`). El sitio, el recorte y H/V son de cada capa.
- Enlace propio del vertical (`Layer::vertical`): los ajustes de una segunda fuente del motor, que el
  lienzo vertical muestra en lugar de la principal (`BuiltSource::vertical`). Solo lo usan las fuentes
  web. Se crea y se quita con `Stage::set_vertical_link`; una nueva llena el lienzo. Las que comparten
  la fuente comparten las dos. Su sonido se desvía (`reroute_audio`) y no se oye, para que las alertas
  no suenen dos veces, salvo que se encienda «Que suene también». Los ajustes de una fuente se cambian
  diciendo el lienzo (`set_text(…, canvas, …)`): sin enlace propio, los dos son la misma.
- Grupos (`src/groups.rs`, `src/stage/groups.rs`, `src/app/group_panel.rs`): `Layer::group` es el
  número de un `Group` de su escena. No existen en el motor: cada fuente sigue siendo una capa normal,
  y el grupo solo decide el orden (sus capas van siempre seguidas, `Scene::fix_groups`), si se ven
  (`Stage::shown`) y si se mueven (`Stage::locked`). Para saber si una capa se ve o está bloqueada se
  usan esas dos, no los campos de `Layer`. Plegado, el ratón lo trata como una sola pieza; con doble
  clic se despliega y se elige la fuente. Compartir una fuente de un grupo comparte el grupo entero.
  Para el Stream Deck, un grupo es una fuente más, por su nombre.
- Importar y exportar (`src/import.rs`, `src/app/import_export.rs`): lee las escenas exportadas por
  SharkStream (`format: sharkstream-escenas`) y el JSON de escenas de OBS, que se programó leyendo
  `obs-scene.c`. Siempre añade, nunca sustituye. Lo que no puede venir va en `left_out` y lo que hay
  que revisar en `to_check`, y se cuenta en un diálogo. Los grupos y las escenas dentro de escenas se
  deshacen en sus fuentes. Las claves del avatar (`spoutsenders`) no están comprobadas con un archivo
  real. Al añadir un tipo de fuente o los filtros, hay que traerlos también aquí.
- Sitio pendiente (`src/pending.rs`, `Layer::pending`): el otro programa coloca según el tamaño de la
  imagen, que no se sabe hasta que la fuente se ve. Mientras, va un sitio aproximado; `Stage::settle`
  lo resuelve desde `App::logic` cuando el motor da el tamaño, y mover la fuente a mano lo anula.
- Contorno y brillo (`motor/puente/brillo.c`, escrito desde cero; `Effects` en `src/scenes.rs`): un
  filtro del motor que el puente pone en la fuente (`ss_source_brillo`) si alguno está encendido, y
  quita si no. Son de la fuente, así que cambian en todas las escenas que la comparten. El contorno
  sale de un mapa de distancias (*jump flooding*) y el brillo de desenfocar la forma reducida; se
  calcula una vez por fotograma aunque la fuente esté en los dos lienzos. Los tamaños son para una
  imagen de 1080 de alto. No puede dibujar fuera de la imagen de la fuente. Los sombreadores se
  compilan al arrancar. Solo para los tipos con fondo transparente (`Kind::takes_effects`).
- Grabación sin fondo (`motor/puente/sin_fondo.c` y `mov.c`; `src/app/transparent.rs`): una fuente
  sola, con su contorno y su brillo, en un `.mov` ProRes 4444 con transparencia y el sonido de la
  mezcla 0 en PCM. Es una vista del motor aparte (`obs_view_add2`, en BGRA, que no toca la
  transparencia) con una fuente propia que dibuja la elegida y divide el color entre la opacidad (los
  editores la esperan así; el avatar, las imágenes y las webs llegan mezclados como valores
  guardados, no como luz, aunque su fuente sea `OBS_SOURCE_SRGB`). La recoge una salida
  propia. Todo lo del archivo ocurre en el hilo de esa vista, para que el disco no frene el sonido del
  directo. `mov.c` no usa libobs: se prueba aquí con `motor/puente/pruebas/mov.c`. Calidad constante
  (`QUALITY`), un hilo por imagen, y archivo legible si se corta (`hybrid_fragmented`). No se usa la
  salida `ffmpeg_output` del motor: convierte los colores con otra matriz de la que anota. A 30 fps se
  guarda una imagen de cada dos. Mide exactamente lo que la grabación (`Resolution::around`), de pie si la
  fuente lo está; si su forma es otra, va entera en el medio. Solo para los tipos con fondo transparente (`Kind::takes_effects`).
- Tipos de capa: avatar por Spout2 (`sharkstream_spout2`, nuestra), pantalla
  (`monitor_capture`), ventana (`window_capture`), juego (`game_capture`), cámara
  (`dshow_input`), imagen (`image_source`) y web (`browser_source`). Las opciones de
  cada una salen de las propiedades de su fuente (`ss_layer_options`).
- Fuente web (`obs-browser`, con CEF): se compila con `ENABLE_BROWSER=ON`. Su código
  incluye Qt sin condiciones (solo lo usa para los paneles y las ayudas emergentes, que
  aquí no aparecen), así que lleva `Qt6Core`, `Qt6Gui` y `Qt6Widgets.dll` en `bin\64bit`.
  Pide `obs-frontend-api.dll`, que sin interfaz no hace nada. Va con aceleración de la tarjeta (`BrowserHWAccel` en
  los datos privados del motor, antes de cargar los módulos). Sus archivos (CEF y
  `obs-browser-page.exe`) van en `core/obs-browser`. Una página nueva mide 1920 × 1080 y
  el panel solo manda el enlace o el tamaño al terminar de escribirlos (cada cambio
  recarga la página); «Recargar» pulsa su botón `refreshnocache` (`ss_source_press`).
  Su sonido va directo a Windows (`reroute_audio` sin tocar), así que lo recoge la
  captura del sonido del equipo.
- Colocación: cada capa va en una caja centrada en (x, y), de `w` × `h`, todo en
  fracciones de su lienzo, con la imagen encajada sin deformarse
  (`OBS_BOUNDS_SCALE_INNER`).
- Ratón en las vistas previas (`src/app/canvas_edit.rs`): la interfaz elige, mueve (con
  imán a bordes y centro) y redimensiona por las esquinas sin deformar. Al soltar, la caja
  queda igual que la imagen. El recuadro de la fuente elegida lo pinta la interfaz encima
  de la vista previa (`paint_box`).
- Transformaciones (`Transform` en `src/scenes.rs`, una por lienzo): giro de 90 en 90,
  volteos (escala negativa: con caja, el motor solo mira su signo) y estirar
  (`OBS_BOUNDS_STRETCH`). De lado, el puente da al motor la caja al revés, porque encaja
  antes de girar.
- Recorte (`Crop`, dentro de `Transform`: uno por lienzo y por escena), en píxeles de la
  imagen de la fuente antes de girarla (`obs_sceneitem_set_crop`, que el motor aplica antes
  de voltear y girar). `Transform::source_side` dice qué lado de la fuente se ve en cada
  lado del lienzo. Alt + arrastrar una esquina recorta los dos lados que se juntan ahí;
  lo que queda conserva su tamaño en el lienzo y la caja pasa a ser la imagen recortada
  (`recropped` en `canvas_edit.rs`); los números del panel hacen lo mismo. Siempre quedan
  al menos 8 px. La caja puede medir hasta 10 lienzos (`Placement::LARGEST`).
- Transiciones (Ajustes): corte, desvanecido (con su duración) o stinger (un vídeo
  `.webm`/`.mov` con transparencia por encima; la escena cambia en el «punto de
  transición», en ms o en fotogramas del vídeo, `tp_type`). Una transición del motor por lienzo (`cut_transition`,
  `fade_transition`, `obs_stinger_transition`, en el canal 0 de cada lienzo); el stinger
  vertical puede tener su propio vídeo o usar el horizontal, y sin vídeo es un corte.
  `ss_transition_configure` crea las nuevas y les pasa la escena que se ve;
  `ss_scene_show` cambia con transición, o al instante al montar o cerrar. Los .webm con
  transparencia los lee `libvpx` (el motor lo elige si el vídeo dice `alpha_mode=1`).
- Menús flotantes (`src/app/menus.rs`): el «+» y el clic derecho sobre una fuente se
  dibujan en una ventanita propia (un viewport de egui), que puede salir de la ventana. Atajos como en OBS: Ctrl+F, Ctrl+S, Ctrl+D, Ctrl+R, Ctrl+Mayús+C/V, Supr y
  las flechas.
- Spout2 (`motor/puente/spout.c`, escrita desde cero): una fuente del motor registrada
  por el puente al arrancar. Lee la lista de emisores (memoria compartida
  `SpoutSenderNames`, huecos de 256 bytes), el activo (`ActiveSenderName`) y la
  descripción del emisor (memoria con su nombre: identificador de textura compartida de
  32 bits, ancho, alto y formato), y abre la textura en el dispositivo del motor
  (`gs_texture_open_shared`): la imagen no pasa por el procesador. Mira el emisor cada
  250 ms y reabre la textura si cambia. Todo ocurre en el hilo gráfico del motor (los
  cambios de ajustes de las fuentes de vídeo también), así que no lleva candados.
  Pendiente de probar con VSeeFace, Warudo y VNyan.
- Iconos de la ventana (`src/icons.rs`): los trazos de `Trazos.qml` de SharkCut, con los
  mismos nombres, y los propios (los tipos de fuente y «subir») dibujados igual. Nunca
  caracteres de la fuente (salían a distintas alturas y alguno no existía en ella).
- Piezas de la ventana (`src/widgets.rs`): botones, pestañas, interruptores, deslizadores,
  medidores y etiquetas de la familia. Todo color, tamaño y radio sale de `src/theme.rs`. Los textos
  que escriben otras personas pasan por `theme::prepare_for`, que añade las fuentes de japonés,
  chino y coreano de Windows la primera vez que hacen falta.
  Lo que tiene el teclado (con Tab) se marca con el acento.
- Cada cambio de escena deja en el registro cuántos fotogramas se retrasaron en los 4 s
  siguientes (`watch_scene_change` en `src/app/mod.rs`), para ver si una transición
  atasca el motor o solo la vista previa.
- Icono: `assets/icons/sharkstream.*`, generado con `tools/icono/generar_icono.py` (el
  sistema de iconos de la familia, con borde coral y ondas de emisión). Va en el `.exe`
  (`winresource`, en `build.rs`) y en la ventana.
- `SharkStream.exe --probar-motor` arranca el motor sin ventana, monta una escena con una
  fuente de cada tipo (sin guardar nada), comparte una entre dos escenas, exporta e importa,
  comprueba dos páginas web en un grupo y el enlace propio del vertical, prueba el contorno y el brillo mirando los colores de la vista previa (la imagen queda en la
  descarga `SharkStream-prueba-del-motor`), prepara un desvanecido, graba una figura sin fondo a la vez que el lienzo, mira sus colores en el archivo y que empiecen en la misma imagen, le hace una foto, cambia de colección, graba tres segundos de cada lienzo (también en 2K, en 4K y reducido a 1080p) y falla si el archivo no
  queda escrito o si el registro tiene algún error; lo ejecuta el
  flujo de GitHub (allí no hay GPU: graba con x264). Aquí (Linux) solo se puede comprobar
  con `cargo test` y `cargo check --target x86_64-pc-windows-gnu`.
- El motor necesita el Visual C++ Redistributable: el instalador lo lleva dentro y lo
  instala si falta.
- La ventana está en `src/app/`: `mod.rs` (la distribución, las vistas previas, la
  grabación y las barras), `live.rs` (directo y cuenta), `stream_info.rs` (título, categoría y
  etiquetas), `activity_panel.rs` (la actividad), `remote.rs` (el Stream Deck), `mixer.rs` (mezclador),
  `scenes_panel.rs` (escenas y fuentes a la izquierda, la fuente elegida a la derecha), con
  `web_panel.rs` (los enlaces de una fuente web) y `group_panel.rs` (los grupos),
  `import_export.rs` (traer y guardar escenas), `transparent.rs` (grabar y fotografiar
  sin fondo), `collections.rs` (las colecciones), `studio.rs` (los modos y lo propio de Grabación),
  `settings_page.rs` (Ajustes), `updates.rs` (el aviso de versión nueva) y `about.rs` («Acerca de», al final de los Ajustes; sin
  Ko-fi, que en la familia solo va en SharkTools y en las webs). Lo que sigue pasando con la ventana minimizada (el directo,
  la grabación, el cierre, la cuenta) va en `App::logic`, no en `App::ui`: minimizada, eframe
  solo llama a la primera, y las vistas previas no se leen. Los ajustes ocupan el sitio de las vistas previas, que
  mientras tanto no se leen.
- Una sola copia abierta (`src/instance.rs`, como en SharkDown): la segunda pide a la
  primera que muestre su ventana y termina. `--probar-motor` no lo mira.
- Durante una grabación o un directo, el equipo y la pantalla no se suspenden
  (`ss_keep_awake`, siempre desde el hilo de la ventana).
- Si el programa se rompe, el motor dice dónde y queda en el registro (`on_crash` en `puente.c`), como
  módulo y dirección. Para ponerle nombres: enlazar con `/MAP` y restar la base del módulo.
- El registro (`src/log.rs`) deja los enlaces web solo con su sitio: los de los overlays
  llevan la clave de su dueña. El de la sesión anterior queda en `registro-anterior.txt`.
- Actualización (`src/update.rs` y `src/app/updates.rs`), como en SharkDown: al abrirse
  pregunta a GitHub por la última versión y avisa bajo la cabecera. Con «Actualizar» baja el
  instalador a `actualizacion\` (en la carpeta de datos), comprueba el SHA-256 que da GitHub
  (`digest`), cierra la ventana y `main` lo abre cuando el motor ya ha parado. Nunca durante una
  grabación o un directo: el botón no está disponible, un directo detiene la descarga y una
  grabación hace esperar a la instalación. El instalador recibe `/ABRIR=1` para volver a abrirla
  (SharkTools también instala en silencio, pero sin eso). La copia portable solo avisa y lleva a
  la web. Una `-dev` se actualiza a su versión final. `SHARKSTREAM_SERVIDOR` apunta a otro
  servidor que responda como GitHub, para probarlo.
- Stream Deck: la aplicación escucha (`src/control.rs`, apagado hasta que se activa en Ajustes) en
  un WebSocket de `127.0.0.1` con puerto y clave nuevos cada vez, que deja en `control.json`
  (carpeta de datos). Rechaza lo que traiga `Origin` (las páginas web) y lo que no dé la clave.
  Manda el estado entero cuando cambia, sin nada de la sesión de Twitch, y contesta a cada orden.
  `src/app/remote.rs` hace lo que piden por los mismos caminos que los botones de la ventana. El
  directo y la información del canal se contestan cuando Twitch responde. Si cambian los mensajes,
  sube `PROTOCOL` en los dos lados.
- Plugin de Stream Deck (`streamdeck/com.kyosumivt.sharkstream.sdPlugin`): JavaScript para el
  Node 24 de la propia aplicación Stream Deck (7.1), sin bibliotecas. `bin/teclas.mjs` decide qué
  muestra y qué pide cada tecla; `bin/sharkstream.mjs` es la conexión; `bin/plugin.mjs` las une.
  Sus UUID no cambian nunca. Al cambiarlo hay que subir su `Version` en `manifest.json`: la
  aplicación la compara con la que está conectada y ofrece actualizarlo. Las imágenes salen de
  `streamdeck/herramientas/imagenes.mjs`. Pruebas: `node --test "streamdeck/pruebas/*.test.mjs"`
  (con un Stream Deck y un SharkStream de mentira). La compilación lo empaqueta con la
  herramienta oficial y lo pone en `streamdeck\SharkStream.streamDeckPlugin`, que abre el botón
  «Instalar el plugin». El nombre «Stream Deck» sí aparece en la interfaz: es el aparato con el
  que se conecta. Kyo lo probó con el suyo antes de publicar la 0.1.4.
- Pasos de la etapa 3 que faltan: mezclador con más sonidos y VOD de Twitch.
- Carpeta de datos: `%APPDATA%\KyoSumiVT\SharkStream` (`src/paths.rs`). `prepare_data_dir` la
  elige al arrancar, antes del registro y con una sola copia abierta: la primera vez copia la
  de las versiones anteriores a la 0.1.3 (`%APPDATA%\SharkStream`), que se queda como estaba.
  Si la copia falla, esa sesión sigue con la antigua.
- `AppUserModelID`: `KyoSumiVT.SharkStream`, el mismo en el programa (`identify` en
  `src/main.rs`) y en sus accesos directos.

## Twitch

- Client ID público de la aplicación registrada por Kyo: `CLIENT_ID` en `src/twitch.rs`.
  Es un cliente público (sin secreto), así que se conecta con el flujo de código de
  dispositivo (`id.twitch.tv/oauth2/device` y `/token`), y se renueva con el
  `refresh_token` sin secreto.
- Permisos pedidos: `channel:read:stream_key`, `channel:manage:broadcast`,
  `user:read:chat` y `user:write:chat` (estos dos, para el chat de una etapa siguiente) y,
  desde la 0.1.4, `moderator:read:followers`, `channel:read:subscriptions`, `bits:read` y
  `channel:read:redemptions`, para la actividad. A una sesión anterior le faltan: se ve en los
  `scopes` de `/validate`, y el panel de actividad ofrece volver a aprobarla («Dar permiso»),
  sin perder mientras tanto la que hay (`back_to_account`).
- Información del directo (`src/twitch/channel.rs`): `GET` y `PATCH /helix/channels` (título,
  `game_id`, `tags`; sin categoría, `"0"`) y `GET /helix/search/categories`. Límites: título de
  140, 10 etiquetas de 25 sin espacios ni símbolos. Lo que se está escribiendo no se pierde si
  cambia desde otro sitio, y lo recién guardado no se vuelve a leer en 10 s.
- Actividad (`src/twitch/activity.rs`): EventSub por WebSocket (`tungstenite`, con el mismo TLS
  que `ureq`) en el hilo que abrió la sesión. Bienvenida, una suscripción por tipo (la que
  Twitch rechaza se anota y no detiene las demás), los últimos 20 seguidores, y a escuchar.
  Sigue los `session_reconnect` (solo hacia `*.twitch.tv`), no repite mensajes, da la conexión
  por perdida tras 40 s de silencio y reintenta con esperas de 2 a 60 s. Los nombres y mensajes
  no se guardan ni van al registro.
- Cada sesión tiene un número (`Twitch::session`): el hilo de la actividad de una sesión vieja
  termina solo. El `refresh_token` se usa una sola vez: `refresh_tokens` recibe el token que
  caducó, para que dos hilos no renueven a la vez.
- `SHARKSTREAM_TWITCH=127.0.0.1:puerto` apunta a un Twitch de mentira, solo en compilaciones de
  desarrollo (`debug_assertions`).
- La sesión se guarda en `twitch.dat`, cifrada con DPAPI (`src/secret.rs`). Solo se olvida
  si Twitch la da por terminada, nunca por un fallo de la red. Ni los tokens
  ni la clave de transmisión se escriben nunca en el registro.
- Todo lo de red va en hilos propios (`ureq`); la ventana recoge los resultados con
  `Twitch::events()` en cada fotograma.
- En este entorno no se puede leer `dev.twitch.tv`: lo de la API se comprobó por búsqueda
  y se programó a la defensiva. Si Twitch responde algo inesperado, sale en el registro.

## Versiones

- 0.1.0: la primera versión que se publica, «lo mínimo» que pidió Kyo: grabar y
  transmitir en Twitch con la cuenta conectada, la ventana definitiva, escenas con los
  lienzos horizontal y vertical, mover y transformar con el ratón, y Spout2. Solo como
  carpeta comprimida.
- 0.1.1: lo mismo, con instalador.
- 0.1.2: las vistas previas por debajo de todo (los menús ya no quedan detrás),
  transiciones (desvanecido y stinger con transparencia) y la fuente web para overlays.
- 0.1.3: iconos dibujados (ya no se desalinean), el punto del stinger en fotogramas, el
  recorte por lienzo y por escena (Alt + arrastrar una esquina) y cajas de hasta 10 lienzos.
  Lleva también la puesta al día con la familia SharkTools: carpeta de datos, aspecto,
  idiomas y actualización.
- 0.1.4: Twitch desde la aplicación: título, categoría y etiquetas, y la actividad del canal. Y el plugin para Stream Deck.
- 0.1.5: importar y exportar escenas, la misma fuente en varias escenas, 2K para la grabación y el
  directo, y contorno y brillo.
- 0.1.6: un enlace para cada lienzo en la misma fuente web y grupos de fuentes.
- 0.1.7: grabar una fuente sin fondo, en 2K o 4K.
- 0.1.8: grabación en 4K, y la grabación sin fondo a la resolución de Ajustes.
- 0.1.9: colecciones de escenas, modo Grabación y fotos sin fondo.
- Mientras se trabaja en la siguiente, la versión lleva `-dev` (por ejemplo
  `0.1.3-dev`); la compilación no deja publicar una versión `-dev`.

## Publicar

- La web de descarga es `web/` (como la de SharkTools: mismo estilo y misma lógica, que
  busca la última versión en GitHub Releases y ofrece su instalador o, mientras no haya,
  su `.zip`). La publica en GitHub Pages el flujo `pages.yml` al cambiar `web/` en `main`
  (Pages tiene que estar activado con la fuente «GitHub Actions»).
- Instalador: `installer/SharkStream.iss` (Inno Setup 6, como el de SharkTools; el archivo
  va en UTF-8 con BOM, o Inno Setup lee mal las tildes). Se instala para el usuario, sin
  permisos de administrador, en `{autopf}\SharkStream`, con accesos directos a
  `bin\64bit\SharkStream.exe`, el del menú Inicio en la carpeta «SharkApps» de la familia.
  Lleva dentro el Visual C++ Redistributable (lo baja la
  compilación) y lo instala, pidiendo permiso, solo si falta. Su `AppId` es fijo:
  `{6C724651-FB0A-4785-8A0A-A80AEDA8DAEF}` (el `id_instalador` del catálogo de SharkTools).
- Cada compilación de Windows hace el instalador (descarga `SharkStream-instalador`). Para
  publicar: la versión sin `-dev` en `Cargo.toml`, `docs/novedades/X.Y.Z.md` y la etiqueta
  `vX.Y.Z`. El flujo «Compilación» comprueba las tres cosas y crea la versión en GitHub
  Releases con ese texto, `SharkStream-X.Y.Z-Setup.exe`, `SharkStream-X.Y.Z-Windows.zip` y
  `SharkStream-X.Y.Z-Codigo-fuente-del-motor.tar`.
- Código fuente del motor (lo piden la GPL y la LGPL): lo reúne `tools/fuentes.sh`, que lee
  las versiones del propio motor. Al actualizar el motor hay que repasar la tabla de
  `licenses/LEEME.md` y los textos de `licenses/motor/`.
- Las licencias de las bibliotecas de Rust se generan al compilar (`about.toml`,
  `tools/licencias/crates.hbs`).
- Firma del código preparada y sin activar: `docs/FIRMA.md`.
- La política de privacidad está dos veces: `PRIVACIDAD.md` y `web/privacidad.html`. Se
  cambian a la vez, y siempre que la aplicación se conecte a un sitio nuevo o guarde algo más.

## Convenciones (las de SharkTools)

- Documentación, textos de la interfaz, nombres de carpetas y flujos, en español.
- Textos de la interfaz en español e inglés, con el mismo `src/i18n.rs` que el resto de la
  familia: `tr("…", "…")` donde se usa cada texto. El idioma se elige en Ajustes
  (`LanguageChoice`; «Automático» es el de Windows) y se guarda en `ajustes.json`. Los
  nombres de escenas y fuentes son de quien los escribe: no se traducen al cambiarlo.
- La web, en español e inglés como la de SharkDown: cada texto va dos veces (`.es` y `.en`),
  botón ES/EN y `?lang=en`; sin elegir, el del navegador. No guarda nada.
- Versiones en GitHub Releases con etiqueta `vX.Y.Z` e instalador de Inno Setup
  `…-Setup.exe`, para que SharkTools pueda instalarla desde su catálogo.
