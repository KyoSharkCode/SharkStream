// The plugin: joins the keys of the Stream Deck with SharkStream. It is started by
// the Stream Deck application, which says in the arguments where to connect.

import { command, drawKey, kindOf, look, needsHolding, textsFor } from "./teclas.mjs";
import { SharkStream } from "./sharkstream.mjs";

/** How long a key has to be held to go live or to end the stream. */
const HOLD = 700;
/** How long the key says it has to be held, after a press that was too short. */
const HINT = 1500;

const argument = (name) => process.argv[process.argv.indexOf(name) + 1];
const info = JSON.parse(argument("-info"));
const texts = textsFor(info.application.language);

const deck = new WebSocket(`ws://127.0.0.1:${argument("-port")}`);
const send = (message) => deck.readyState === WebSocket.OPEN && deck.send(JSON.stringify(message));
const log = (message) => send({ event: "logMessage", payload: { message } });

/** The keys on screen, by their context. */
const keys = new Map();
/** The context of the key whose settings are open, if any. */
let inspected = null;

const shark = new SharkStream({ version: info.plugin.version, changed: refresh, log });

function refresh() {
	for (const key of keys.values()) paint(key);
	tellInspector();
}

/** Shows a key as it has to be, sending only what is new. */
function paint(key) {
	// Inside a multi-action a key has no picture of its own.
	if (key.multi) return;
	const now = look(key.kind, key.settings, shark.state, texts, Date.now());
	if (key.hint) now.title = texts.hold.replace(" ", "\n");
	const image = drawKey(now.icon, now.color, now.background);
	const { context, shown } = key;
	if (key.states && shown.state !== now.state) {
		send({ event: "setState", context, payload: { state: now.state } });
	}
	if (shown.image !== image) {
		send({
			event: "setImage",
			context,
			payload: { image: `data:image/svg+xml,${encodeURIComponent(image)}`, target: 0 },
		});
	}
	if (shown.title !== now.title) send({ event: "setTitle", context, payload: { title: now.title, target: 0 } });
	key.shown = { state: now.state, image, title: now.title };
}

async function run(key, on) {
	const { context } = key;
	const wanted = command(key.kind, key.settings, on);
	try {
		if (!wanted) throw new Error("the key is not set up");
		await shark.ask(wanted);
		// The others show it on their own.
		if (key.kind === "channel") send({ event: "showOk", context });
	} catch (error) {
		log(`${key.kind}: ${error.message}`);
		send({ event: "showAlert", context });
	}
}

function keyDown(key, payload) {
	if (payload.isInMultiAction) {
		const chosen = key.states ? payload.userDesiredState === 1 : undefined;
		void run(key, chosen);
		return;
	}
	if (!shark.state || !needsHolding(key.kind, key.settings, shark.state)) {
		void run(key);
		return;
	}
	// What it was when the finger went down is what it is going to change.
	const on = shark.state.stream.state === "off";
	clearTimeout(key.holding);
	clearTimeout(key.hint);
	key.hint = null;
	key.holding = setTimeout(() => {
		key.holding = null;
		void run(key, on);
	}, HOLD);
}

function keyUp(key) {
	if (!key.holding) return;
	clearTimeout(key.holding);
	key.holding = null;
	key.hint = setTimeout(() => {
		key.hint = null;
		paint(key);
	}, HINT);
	paint(key);
}

/** The settings of a key need the scenes and the sources to choose from. */
function tellInspector() {
	if (inspected) send({ event: "sendToPropertyInspector", context: inspected, payload: { state: shark.state } });
}

function forget(context) {
	const key = keys.get(context);
	if (!key) return;
	clearTimeout(key.holding);
	clearTimeout(key.hint);
	keys.delete(context);
}

deck.onopen = () => {
	send({ event: argument("-registerEvent"), uuid: argument("-pluginUUID") });
	shark.start();
};

deck.onmessage = ({ data }) => {
	const { event, action, context, payload } = JSON.parse(data);
	const key = keys.get(context);
	switch (event) {
		case "willAppear": {
			forget(context);
			const kind = kindOf(action);
			const appeared = {
				context,
				kind,
				settings: payload.settings ?? {},
				multi: payload.isInMultiAction === true,
				states: !["scene", "channel"].includes(kind),
				shown: {},
				holding: null,
				hint: null,
			};
			keys.set(context, appeared);
			paint(appeared);
			break;
		}
		case "willDisappear":
			forget(context);
			break;
		case "didReceiveSettings":
			if (key) {
				key.settings = payload.settings ?? {};
				paint(key);
			}
			break;
		case "keyDown":
			if (key) keyDown(key, payload);
			break;
		case "keyUp":
			if (key) keyUp(key);
			break;
		case "propertyInspectorDidAppear":
			inspected = context;
			tellInspector();
			break;
		case "propertyInspectorDidDisappear":
			if (inspected === context) inspected = null;
			break;
		case "sendToPlugin":
			// Its settings are ready and ask for the state.
			inspected = context;
			tellInspector();
			break;
	}
};

// Without the Stream Deck application there is nothing to do.
deck.onclose = () => process.exit(0);

// The clocks of the stream and of the recording.
setInterval(() => {
	for (const key of keys.values()) if (key.kind === "stream" || key.kind === "record") paint(key);
}, 1000);
