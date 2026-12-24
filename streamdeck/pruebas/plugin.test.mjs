// The whole plugin, between a pretend Stream Deck and a pretend SharkStream.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as pause } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { Server } from "./servidor.mjs";

const folder = mkdtempSync(join(tmpdir(), "sharkstream-plugin-"));
const uuid = (kind) => `com.kyosumivt.sharkstream.${kind}`;
const state = {
	scenes: [{ name: "Juego", sources: [{ name: "Cámara", h: true, v: true }] }, { name: "Pausa", sources: [] }],
	scene: "Juego",
	stream: { state: "off", since: null },
	recording: { state: "off", since: null },
	muted: { desktop: false, microphone: false },
	channel: { title: "Hola", category: { id: "", name: "" }, tags: [] },
};
let deck, shark, plugin;

const is = (event, context) => (message) => message.event === event && message.context === context;
const title = (context, text) => (message) => is("setTitle", context)(message) && message.payload.title === text;
const appear = (context, kind, settings = {}, more = {}) =>
	deck.send({ event: "willAppear", action: uuid(kind), context, payload: { settings, isInMultiAction: false, ...more } });
const press = (event, context, payload = {}) => deck.send({ event, context, payload });
const tell = (changes) => shark.send({ type: "state", state: { ...state, ...changes } });

before(async () => {
	deck = await Server.start();
	shark = await Server.start();
	const info = { application: { language: "es" }, plugin: { uuid: "com.kyosumivt.sharkstream", version: "1.0.0.0" } };
	const main = fileURLToPath(new URL("../com.kyosumivt.sharkstream.sdPlugin/bin/plugin.mjs", import.meta.url));
	const parameters = ["-port", deck.port, "-pluginUUID", "ABC", "-registerEvent", "registerPlugin"];
	plugin = spawn(process.execPath, [main, ...parameters, "-info", JSON.stringify(info)], {
		env: { ...process.env, SHARKSTREAM_DATOS: folder },
		stdio: "inherit",
	});
	await deck.next((message) => message.event === "registerPlugin" && message.uuid === "ABC", "register");
});

after(() => {
	plugin.kill();
	deck.close();
	shark.close();
	rmSync(folder, { recursive: true });
});

test("waits for SharkStream, and gives it the key", async () => {
	appear("escena", "scene", { scene: "Juego" });
	await deck.next(title("escena", "Juego"));
	press("keyDown", "escena");
	await deck.next(is("showAlert", "escena"), "alert");

	writeFileSync(join(folder, "control.json"), JSON.stringify({ port: shark.port, key: "clave", protocol: 1 }));
	const hello = await shark.next((message) => message.type === "hello", "hello");
	assert.deepEqual(hello, { type: "hello", key: "clave", version: "1.0.0.0" });
	deck.clear();
	shark.send({ type: "welcome", protocol: 1 });
	tell({});
	const image = await deck.next(is("setImage", "escena"), "picture");
	assert.match(decodeURIComponent(image.payload.image), /#17424A/);
});

test("a press asks for the scene, and the key follows what happens", async () => {
	appear("pausa", "scene", { scene: "Pausa" });
	press("keyDown", "pausa");
	const asked = await shark.next((message) => message.do === "scene", "scene");
	assert.equal(asked.name, "Pausa");
	shark.send({ type: "done", id: asked.id, ok: true });
	deck.clear();
	tell({ scene: "Pausa" });
	await deck.next(is("setImage", "pausa"), "lit");
	await deck.next(is("setImage", "escena"), "not lit");
	tell({ scene: "Pausa" });
	await pause(200);
	assert.deepEqual(deck.arrived, [], "nothing new is sent when nothing changes");
});

test("a refusal shows the alert", async () => {
	press("keyDown", "pausa");
	const asked = await shark.next((message) => message.do === "scene", "scene");
	shark.send({ type: "done", id: asked.id, ok: false, error: "no existe" });
	await deck.next(is("showAlert", "pausa"), "alert");
	await deck.next((message) => message.event === "logMessage" && /no existe/.test(message.payload.message), "log");
});

test("the stream needs a long press", async () => {
	appear("directo", "stream");
	await deck.next(title("directo", "Directo"));
	press("keyDown", "directo");
	await pause(150);
	press("keyUp", "directo");
	await deck.next(title("directo", "Mantén\npulsado"));
	await pause(800);
	assert.ok(!shark.arrived.some((message) => message.do === "stream"));

	press("keyDown", "directo");
	const asked = await shark.next((message) => message.do === "stream", "stream");
	assert.equal(asked.on, true);
	shark.send({ type: "done", id: asked.id, ok: true });
	tell({ stream: { state: "on", since: Date.now() - 65_000 } });
	press("keyUp", "directo");
	await deck.next(title("directo", "1:05"));
	await deck.next(title("directo", "1:06"));
});

test("in a multi-action it does what was chosen, at once", async () => {
	appear("multi", "mute", {}, { isInMultiAction: true });
	press("keyDown", "multi", { isInMultiAction: true, userDesiredState: 1 });
	const mute = await shark.next((message) => message.do === "mute", "mute");
	assert.deepEqual([mute.sound, mute.on], ["microphone", true]);
	appear("multi2", "stream", {}, { isInMultiAction: true });
	press("keyDown", "multi2", { isInMultiAction: true, userDesiredState: 0 });
	assert.equal((await shark.next((message) => message.do === "stream", "stream")).on, false);
});

test("the settings get the state", async () => {
	deck.send({ event: "sendToPlugin", action: uuid("scene"), context: "escena", payload: { ask: "state" } });
	const told = await deck.next(is("sendToPropertyInspector", "escena"), "state");
	assert.equal(told.payload.state.scenes.length, 2);
});

test("it comes back when SharkStream does", async () => {
	deck.clear();
	shark.drop();
	const image = await deck.next(is("setImage", "escena"), "dim");
	assert.match(decodeURIComponent(image.payload.image), /#5F6778/);
	await shark.next((message) => message.type === "hello", "hello again");
	tell({});
	await deck.next(is("setImage", "escena"), "lit again");
});

test("it ends with the Stream Deck application", async () => {
	const ended = new Promise((resolve) => plugin.on("exit", resolve));
	deck.drop();
	assert.equal(await ended, 0);
});
