import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import {
	channelMatches,
	clock,
	COLORS,
	command,
	ICONS,
	kindOf,
	look,
	needsHolding,
	textsFor,
	wrap,
} from "../com.kyosumivt.sharkstream.sdPlugin/bin/teclas.mjs";
import { folder, images } from "../herramientas/imagenes.mjs";

const plugin = fileURLToPath(new URL("../com.kyosumivt.sharkstream.sdPlugin/", import.meta.url));
const read = (name) => JSON.parse(readFileSync(plugin + name, "utf8"));
const texts = textsFor("es");
const state = {
	scenes: [
		{ name: "Juego", sources: [{ name: "Cámara", h: true, v: false }] },
		{ name: "Pausa", sources: [] },
	],
	scene: "Juego",
	stream: { state: "off", since: null },
	recording: { state: "off", since: null },
	muted: { desktop: false, microphone: true },
	channel: { title: "Hola", category: { id: "1", name: "Portal" }, tags: ["VTuber", "Español"] },
};
const see = (kind, settings, changes = {}) => look(kind, settings, { ...state, ...changes }, texts, 100_000);

test("the scene on screen is lit, and the ones that are not there are dim", () => {
	assert.equal(see("scene", { scene: "Juego" }).background, COLORS.accentBackground);
	assert.equal(see("scene", { scene: "Pausa" }).color, COLORS.text);
	assert.equal(see("scene", { scene: "Otra" }).color, COLORS.dim);
	assert.equal(see("scene", {}).title, "Elige una");
});

test("the stream and the recording show their time", () => {
	const on = { state: "on", since: 35_000 };
	assert.deepEqual([see("stream", {}, { stream: on }).title, see("stream", {}, { stream: on }).state], ["1:05", 1]);
	assert.equal(see("record", {}, { recording: on }).background, COLORS.onBackground);
	assert.equal(see("stream", {}, { stream: { state: "reconnecting", since: 1 } }).title, "Reconecta");
	assert.equal(see("record", {}).title, "Grabar");
	assert.equal(clock(0, 3_723_000), "1:02:03");
	// The clocks of two programs may differ a little.
	assert.equal(clock(5000, 4000), "0:00");
});

test("what is muted is red, and what is hidden is not lit", () => {
	assert.equal(see("mute", {}).icon, "micro-silencio");
	assert.equal(see("mute", { sound: "desktop" }).icon, "sonido");
	assert.equal(see("source", { source: "Cámara" }).state, 1);
	assert.equal(see("source", { source: "Cámara", canvas: "vertical" }).icon, "fuente-oculta");
	assert.equal(see("source", { source: "Cámara" }, { scene: "Pausa" }).color, COLORS.dim);
});

test("the information is lit when the channel already has it", () => {
	assert.ok(channelMatches(state.channel, { title: "Hola " }));
	assert.ok(channelMatches(state.channel, { category: { id: "1", name: "Portal" }, tags: "vtuber, español" }));
	assert.ok(!channelMatches(state.channel, { title: "Adiós", category: { id: "1", name: "Portal" } }));
	assert.ok(!channelMatches(state.channel, {}));
	assert.ok(!channelMatches(null, { title: "Hola" }));
});

test("without SharkStream every key is dim", () => {
	for (const { UUID } of read("manifest.json").Actions) {
		assert.equal(look(kindOf(UUID), {}, null, texts, 0).color, COLORS.dim);
	}
});

test("every key knows what to ask", () => {
	assert.deepEqual(command("scene", { scene: "Pausa" }), { do: "scene", name: "Pausa" });
	assert.equal(command("scene", {}), null);
	assert.deepEqual(command("mute", {}, true), { do: "mute", sound: "microphone", on: true });
	assert.deepEqual(command("source", { source: "Cámara" }), {
		do: "source",
		name: "Cámara",
		canvas: "both",
		on: undefined,
	});
	assert.equal(command("channel", { title: " " }), null);
	assert.deepEqual(command("channel", { title: "Hola", tags: "VTuber, Español" }), {
		do: "channel",
		title: "Hola",
		category: undefined,
		tags: ["VTuber", "Español"],
	});
});

test("going live and ending have to be held, cancelling does not", () => {
	assert.ok(needsHolding("stream", {}, state));
	assert.ok(needsHolding("stream", {}, { ...state, stream: { state: "on", since: 1 } }));
	assert.ok(!needsHolding("stream", {}, { ...state, stream: { state: "starting", since: null } }));
	assert.ok(!needsHolding("stream", { hold: false }, state));
	assert.ok(!needsHolding("record", {}, state));
});

test("the titles fit in two lines", () => {
	assert.equal(wrap("Juego"), "Juego");
	assert.equal(wrap("Solo charla"), "Solo\ncharla");
	assert.equal(wrap("Escena de inicio del directo"), "Escena de\ninicio de…");
	assert.equal(wrap("Superhipermegaescenario"), "Superhiper\nmegaescen…");
	assert.equal(wrap("🦈".repeat(12)), `${"🦈".repeat(10)}\n🦈🦈`);
	for (const language of ["es", "en"]) {
		for (const text of Object.values(textsFor(language))) assert.ok(wrap(text).split("\n").length <= 2);
	}
});

test("the manifest, its translation and its pictures go together", () => {
	const manifest = read("manifest.json");
	const spanish = read("es.json");
	for (const action of manifest.Actions) {
		const translated = spanish[action.UUID];
		assert.ok(translated?.Name && translated.Tooltip, action.UUID);
		assert.equal(translated.States?.length ?? 1, action.States.length);
		for (const image of [action.Icon, ...action.States.map((state) => state.Image)]) {
			assert.ok(existsSync(`${plugin}${image}.svg`), image);
		}
	}
	assert.equal(Object.keys(spanish).filter((key) => key.startsWith("com.")).length, manifest.Actions.length);
});

test("the pictures are the ones their tool draws", () => {
	for (const [name, svg] of Object.entries(images)) {
		assert.equal(readFileSync(`${folder}${name}.svg`, "utf8").trim(), svg, name);
	}
	assert.ok(Object.values(ICONS).every((path) => path.startsWith("M")));
});
