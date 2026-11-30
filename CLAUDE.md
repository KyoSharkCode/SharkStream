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

## Convenciones (las de SharkTools)

- Documentación, textos de la interfaz, nombres de carpetas y flujos, en español.
- Textos de la interfaz en español e inglés.
- Versiones en GitHub Releases con etiqueta `vX.Y.Z` e instalador de Inno Setup
  `…-Setup.exe`, para que SharkTools pueda instalarla desde su catálogo.
