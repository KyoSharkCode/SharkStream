# Política de privacidad de SharkStream

*Última actualización: 24 de diciembre de 2026*

**En resumen:** SharkStream no recoge datos tuyos. No tiene publicidad, estadísticas de uso
ni telemetría, y no pasa por ningún servidor nuestro: habla directamente con Twitch desde tu
equipo, y con GitHub para saber si hay una versión nueva. Lo que grabas se guarda en tu equipo.

## Lo que SharkStream no hace

- No nos envía nada: ni tus directos, ni tus grabaciones, ni tus escenas, ni tu cuenta.
- No recoge estadísticas de uso, informes de fallos ni identificadores de tu equipo.
- No tiene publicidad ni servicios de análisis.
- No saca de tu equipo la imagen ni el sonido que captura, salvo durante un directo. Mientras
  está abierta usa tu micrófono, el sonido del equipo y las fuentes que hayas añadido, para
  mostrarte las vistas previas y los medidores.

## Cuándo se conecta a internet

SharkStream solo se conecta en estos casos:

1. **Al conectar tu cuenta de Twitch.** Lo haces tú, desde Ajustes, con un código que
   confirmas en la web de Twitch: SharkStream nunca ve tu contraseña. Desde entonces, al
   abrirse y mientras está abierta, habla con Twitch (`id.twitch.tv`, `api.twitch.tv` y
   `eventsub.wss.twitch.tv`) para mantener la sesión, pedir tu clave de transmisión, leer y
   cambiar el título, la categoría y las etiquetas de tu canal, y mostrarte su actividad:
   seguidores, suscripciones, bits, raids y canjes de puntos. Los permisos que pide son para
   eso y para leer y escribir en tu chat, que aún no tiene su sitio en la aplicación y no se
   usa. Los nombres y los mensajes de la actividad solo se muestran: no se guardan en ningún
   sitio y desaparecen al cerrar SharkStream.
2. **Al transmitir.** Tu imagen y tu sonido van a los servidores de Twitch, desde que pulsas
   el botón del directo hasta que lo terminas. Antes pregunta a Twitch
   (`ingest.twitch.tv`) cuál es el servidor más cercano.
3. **Al usar una fuente web.** Cada página que añades como fuente se carga desde su sitio,
   como en un navegador, y puede guardar sus propias cookies en la carpeta de datos de
   SharkStream.
4. **Para buscar versiones nuevas.** Al abrirse, pregunta a GitHub (`api.github.com`) cuál es
   la última versión publicada y, si hay una nueva, te avisa. Si pulsas «Actualizar», descarga
   su instalador de GitHub (`github.com`), comprueba su huella SHA-256 y lo instala. Sin tu
   clic no descarga nada.
5. **Al abrir enlaces.** Si pulsas un enlace, se abre en tu navegador.

En esas conexiones, cada sitio recibe lo que recibe cualquier página web que visitas: tu
dirección IP y datos técnicos de la petición (entre ellos, la versión de SharkStream que usas). Lo que hagan con esos datos se rige por sus
propias políticas de privacidad. La de Twitch:
<https://www.twitch.tv/p/legal/privacy-notice/>. La de GitHub:
<https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement>

## Lo que se guarda en tu equipo

- **Tus grabaciones**, en la carpeta `SharkStream` de tus videos, y **tus fotos**, en la de tus
  imágenes.
- **Tus ajustes y tus escenas**, en la carpeta de datos de la app
  (`%APPDATA%\KyoSumiVT\SharkStream`). Las escenas incluyen los enlaces de tus fuentes web. Las
  colecciones que eliminas se quedan ahí, apartadas, hasta que las borres.
  Si las exportas, eliges si el archivo lleva esos enlaces; se guarda donde tú digas.
- **Tu sesión de Twitch**, en la misma carpeta y cifrada con tu cuenta de Windows: no sirve
  en otro equipo ni en otra cuenta. Se borra al pulsar «Desconectar» en Ajustes. También
  puedes quitarle el permiso desde los ajustes de tu cuenta de Twitch, en «Conexiones».
- **El registro** de la última vez que la usaste y el de la anterior, para saber qué pasó si
  algo falla. Llevan el nombre de tu canal de Twitch, el de tus dispositivos y la carpeta de
  tus grabaciones, pero nunca la clave de transmisión ni la sesión, y los enlaces quedan sin
  su parte privada. Solo salen de tu equipo si tú los compartes.
- **Los datos de las páginas** de tus fuentes web (sus cookies y su caché).

## El control desde Stream Deck

Está apagado hasta que lo activas en Ajustes. Con él, el plugin de Stream Deck habla con
SharkStream dentro de tu equipo, sin salir a internet: le pide lo que pulsas y recibe los
nombres de tus escenas y fuentes, el estado del directo, de la grabación y del sonido, y el
título, la categoría y las etiquetas de tu canal. Nunca recibe la clave de transmisión ni tu
sesión de Twitch. Se reconocen con una clave que cambia cada vez y que está en la carpeta de
datos mientras SharkStream está abierta. Lo que eliges para cada botón lo guarda la aplicación
Stream Deck.

## Borrar tus datos

Las versiones anteriores a la 0.1.3 usaban la carpeta `%APPDATA%\SharkStream`. La primera vez
que se abre, la 0.1.3 copia todo a la carpeta nueva y deja la antigua como estaba, por si
hiciera falta: cuando veas que todo está en su sitio, puedes borrarla.

Para borrarlo todo, desinstala SharkStream y borra su carpeta de datos.

## La página de descarga

La página de descarga (<https://kyosharkcode.github.io/SharkStream/>) está alojada en GitHub
Pages, consulta la última versión a GitHub y carga sus tipografías de Google Fonts. No usa
cookies ni estadísticas propias.

## Cambios y contacto

Si esta política cambia, se actualizará aquí, con su fecha. Para cualquier duda, abre un
*issue* en <https://github.com/KyoSharkCode/SharkStream/issues>.
