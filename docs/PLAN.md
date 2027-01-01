# Plan de SharkStream

Lo que incluye cada etapa y cómo va. Las decisiones técnicas están en
[CLAUDE.md](../CLAUDE.md) y lo que trae cada versión, en [novedades](novedades/).

| Etapa | Qué incluye | Estado |
| --- | --- | --- |
| 0. Cimientos | Motor fijado y compilado en GitHub, licencia y créditos | Hecha |
| 1. Primer latido | La aplicación arranca el motor y muestra la pantalla en la vista previa | Hecha |
| 2. Grabar y transmitir | Codificador de GPU, audio, grabación y directo en Twitch, con la cuenta conectada | Hecha (versión 0.1.0) |
| 3. Escenas, fuentes y lienzo vertical | La ventana definitiva; escenas con fuentes de pantalla, ventana, juego, cámara e imagen; una escena, dos disposiciones (horizontal y vertical); mover con el ratón; transiciones (desvanecido y stinger con transparencia); mezclador con pistas y VOD de Twitch; información del directo y actividad; fuente de navegador | En curso: la ventana, el lienzo vertical, las transiciones y la fuente web están hechos (0.1.x), y la información del directo y la actividad, en la 0.1.4; faltan las pistas y el VOD |
| 4. Spout2 | Fuente propia para el avatar | Hecha (probada con el avatar de Kyo) |
| 5. Directo vertical y cámara virtual | El directo de los dos lienzos a la vez y una cámara virtual para cada uno | Pendiente |
| 6. Estreno | Instalador y entrada en el catálogo de SharkTools | En curso: instalador desde la 0.1.1 |

## La 0.1.3

Una versión grande, hecha por partes (un *pull request* cada una):

| Parte | Qué incluye |
| --- | --- |
| Recorte e iconos | Recorte por lienzo, iconos dibujados y el punto del stinger en fotogramas |
| Fase 0 · Fallos | Los fallos encontrados en el repaso de la aplicación |
| Fase 1 · Casa en orden | Documentos, web, instalador, publicación y carpeta de datos, como el resto de la familia |
| Fase 2 · Interfaz | El tema de la familia, los iconos comunes y «Acerca de» |
| Fase 3 · Idiomas | Elegir español o inglés en la aplicación y en la web |
| Actualización | Que la aplicación avise de sus versiones nuevas y se instalen con un clic |

## La 0.1.4

Twitch desde la aplicación: el título, la categoría y las etiquetas del directo, y la
actividad del canal (seguidores, suscripciones, bits, raids y canjes). Y el plugin para
Stream Deck: escenas, directo, grabación, sonido, fuentes e información del directo.

## La 0.1.5

Importar escenas de un archivo (las exportadas por SharkStream y las de otros programas de
streaming) y exportarlas; la misma fuente en varias escenas; y 1080p o 2K, por separado,
para la grabación y para el directo; y contorno y brillo propios para las fuentes con fondo
transparente (avatar, imagen y web). El directo en 2K queda a prueba: Twitch lo ofrece con
su emisión mejorada, que está por hacer.

## La 0.1.6

Una fuente web con un enlace para cada lienzo, y grupos de fuentes: varios enlaces en una sola fila de
la lista.

## La 0.1.7

Grabar una sola fuente (el avatar, una imagen o una página) sin fondo, en un `.mov` con
transparencia y sonido, con su tamaño original, en 2K o en 4K.

## La 0.1.8

Grabación en 4K, con la grabación sin fondo a la misma resolución.

## La 0.1.9

Colecciones de escenas, el modo «Grabación» (el lienzo y el avatar en archivos aparte con un solo
botón, y los sonidos también en pistas separadas) y fotos sin fondo en PNG.

Ideas que quedan para el modo Grabación: pausar, marcar momentos para encontrarlos al editar y grabar
los dos lienzos a la vez.

## Más adelante

Sin orden cerrado: filtros para las fuentes, textos y videos como fuente, el sonido de una
aplicación concreta, atajos de teclado globales, deshacer y la emisión mejorada de Twitch
(la que admite 2K). Al llegar los textos, los videos y los filtros, la importación de
escenas tiene que traerlos.
