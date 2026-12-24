// Draws the pictures of the plugin from the same strokes the keys use
// (bin/teclas.mjs). The icon of the plugin (imgs/plugin.png and @2x) is the one of
// SharkStream, made by tools/icono/generar_icono.py. Run it after changing an icon:
//   node streamdeck/herramientas/imagenes.mjs

import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { COLORS, drawKey, ICONS } from "../com.kyosumivt.sharkstream.sdPlugin/bin/teclas.mjs";

const plain = (icon) => drawKey(icon, COLORS.text, COLORS.background);
const red = (icon) => drawKey(icon, COLORS.on, COLORS.onBackground);
const lit = (icon) => drawKey(icon, COLORS.accent, COLORS.accentBackground);
// The fin and the waves of assets/icons/sharkstream.svg.
const FIN =
	"M6.11 12.4A6.8 6.8 0 0 1 6.11 5.6M17.89 12.4A6.8 6.8 0 0 0 17.89 5.6M4.14 14.51A9.6 9.6 0 0 1 4.14 3.49" +
	"M19.86 14.51A9.6 9.6 0 0 0 19.86 3.49M3 18c4-1 7-6 9-14 1 6 4 11 9 14";

/** For the list of actions: a white stroke without background, as the Stream Deck asks. */
const listed = (path, size) =>
	`<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24">` +
	`<path d="${path}" fill="none" stroke="#FFFFFF" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>`;

export const images = {
	"teclas/escena": plain("escena"),
	"teclas/directo": plain("directo"),
	"teclas/directo-activo": red("directo"),
	"teclas/grabar": plain("grabar"),
	"teclas/grabar-activo": red("grabar"),
	"teclas/micro": plain("micro"),
	"teclas/micro-silencio": red("micro-silencio"),
	"teclas/fuente": lit("fuente"),
	"teclas/fuente-oculta": plain("fuente-oculta"),
	"teclas/informacion": plain("informacion"),
	"lista/sharkstream": listed(FIN, 28),
	...Object.fromEntries(
		["escena", "directo", "grabar", "micro", "fuente", "informacion"].map((name) => [
			`lista/${name}`,
			listed(ICONS[name], 20),
		]),
	),
};

export const folder = fileURLToPath(new URL("../com.kyosumivt.sharkstream.sdPlugin/imgs/", import.meta.url));

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	for (const [name, svg] of Object.entries(images)) {
		mkdirSync(folder + name.split("/")[0], { recursive: true });
		writeFileSync(`${folder}${name}.svg`, `${svg}\n`);
	}
	console.log(`${Object.keys(images).length} imágenes`);
}
