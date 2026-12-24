// The settings of a key. The Stream Deck application calls
// connectElgatoStreamDeckSocket; the scenes, the sources and what the channel has
// now come from the plugin.

const TEXTS = {
	es: {
		closed: "Abre SharkStream y, en Ajustes, activa «Permitir el control desde Stream Deck».",
		scene: "Escena",
		choose: "Elige una…",
		gone: "{} (ya no está)",
		hold: "Mantener pulsado para iniciar y terminar",
		holdNote: "Así un toque sin querer no empieza ni corta tu directo.",
		recordNote: "Un toque empieza a grabar y otro termina. No hay nada que elegir.",
		sound: "Qué silencia",
		microphone: "Micrófono",
		desktop: "Sonido del equipo",
		source: "Fuente",
		canvas: "Lienzo",
		both: "Los dos",
		horizontal: "Solo el horizontal",
		vertical: "Solo el vertical",
		sourceNote: "Actúa en la escena que se ve, si tiene una fuente con ese nombre.",
		copy: "Copiar lo que tiene ahora mi canal",
		copyNote: "Prepara el directo en SharkStream, cópialo aquí y este botón lo pondrá siempre igual.",
		title: "Título",
		category: "Categoría",
		clear: "Quitar",
		tags: "Etiquetas",
		channelNote: "Lo que dejes vacío no se cambia.",
	},
	en: {
		closed: "Open SharkStream and, in Settings, turn on “Allow control from Stream Deck”.",
		scene: "Scene",
		choose: "Choose one…",
		gone: "{} (no longer there)",
		hold: "Keep pressing to go live and to end",
		holdNote: "So an accidental touch neither starts nor cuts your stream.",
		recordNote: "One press starts recording and another ends it. There is nothing to choose.",
		sound: "What it mutes",
		microphone: "Microphone",
		desktop: "Computer sound",
		source: "Source",
		canvas: "Canvas",
		both: "Both",
		horizontal: "Only the horizontal one",
		vertical: "Only the vertical one",
		sourceNote: "It acts on the scene on screen, if it has a source with that name.",
		copy: "Copy what my channel has now",
		copyNote: "Prepare the stream in SharkStream, copy it here, and this key will always set it like that.",
		title: "Title",
		category: "Category",
		clear: "Remove",
		tags: "Tags",
		channelNote: "What you leave empty is not changed.",
	},
};

const byId = (id) => document.getElementById(id);
let texts = TEXTS.en;
let settings = {};
let state = null;
let save = () => {};

/** Fills a list with `names`, keeping the chosen one even if it is no longer there. */
function fill(list, names, chosen) {
	const options = [new Option(texts.choose, "")];
	for (const name of names) options.push(new Option(name, name));
	if (chosen && !names.includes(chosen)) {
		options.push(new Option(state ? texts.gone.replace("{}", chosen) : chosen, chosen));
	}
	// Replacing it while it is open would close it.
	const same = list.options.length === options.length && options.every((o, i) => o.text === list.options[i].text);
	if (!same) list.replaceChildren(...options);
	list.value = chosen ?? "";
}

function showState() {
	byId("estado").textContent = texts.closed;
	byId("estado").hidden = state !== null;
	fill(byId("scene"), [...new Set(state?.scenes.map((scene) => scene.name) ?? [])], settings.scene);
	const sources = state?.scenes.flatMap((scene) => scene.sources.map((source) => source.name)) ?? [];
	fill(byId("source"), [...new Set(sources)], settings.source);
	byId("copy").disabled = !state?.channel;
}

function showSettings() {
	for (const field of document.querySelectorAll("[data-setting]")) {
		const value = settings[field.dataset.setting];
		if (field.type === "checkbox") field.checked = value !== false;
		else if (field.id === "sound") field.value = value ?? "microphone";
		else if (field.id === "canvas") field.value = value ?? "both";
		else if (field !== document.activeElement) field.value = value ?? "";
	}
	byId("category").value = settings.category?.name ?? "";
	byId("clear").disabled = !settings.category;
}

function change(changes) {
	settings = { ...settings, ...changes };
	save();
	showSettings();
}

for (const field of document.querySelectorAll("[data-setting]")) {
	const written = field.matches("textarea, input[type=text]");
	field.addEventListener(written ? "input" : "change", () => {
		change({ [field.dataset.setting]: field.type === "checkbox" ? field.checked : field.value });
	});
}
// The title of a stream is a single line.
byId("title").addEventListener("keydown", (event) => event.key === "Enter" && event.preventDefault());
byId("clear").addEventListener("click", () => change({ category: undefined }));
byId("copy").addEventListener("click", () => {
	const { title, category, tags } = state.channel;
	change({ title, category: category.id ? category : undefined, tags: tags.join(", ") });
});

window.connectElgatoStreamDeckSocket = (port, uuid, event, info, actionInfo) => {
	const { application } = JSON.parse(info);
	const { action, payload } = JSON.parse(actionInfo);
	const language = application.language === "es" ? "es" : "en";
	texts = TEXTS[language];
	document.documentElement.lang = language;
	for (const element of document.querySelectorAll("[data-text]")) {
		element.textContent = texts[element.dataset.text];
	}
	settings = payload.settings ?? {};
	const kind = action.split(".").at(-1);
	for (const section of document.querySelectorAll("[data-kind]")) section.hidden = section.dataset.kind !== kind;

	const deck = new WebSocket(`ws://127.0.0.1:${port}`);
	const send = (message) => deck.send(JSON.stringify(message));
	save = () => send({ event: "setSettings", action, context: uuid, payload: settings });
	deck.onopen = () => {
		send({ event, uuid });
		send({ event: "sendToPlugin", action, context: uuid, payload: { ask: "state" } });
	};
	deck.onmessage = ({ data }) => {
		const message = JSON.parse(data);
		if (message.event === "sendToPropertyInspector") {
			state = message.payload.state;
			showState();
		} else if (message.event === "didReceiveSettings") {
			settings = message.payload.settings ?? {};
			showSettings();
			showState();
		}
	};
	showSettings();
	showState();
};
