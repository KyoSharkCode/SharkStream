// What each key shows and does, from the state of SharkStream and the settings of
// the key. Nothing here talks to anyone: that is what plugin.mjs is for.

const UUID = "com.kyosumivt.sharkstream.";

/** The kind of a key: "scene", "stream", "record", "mute", "source" or "channel". */
export const kindOf = (action) => (action.startsWith(UUID) ? action.slice(UUID.length) : "");

// The colours of the application (src/theme.rs).
export const COLORS = {
	background: "#14161C",
	text: "#E6E8EE",
	dim: "#5F6778",
	accent: "#6FE3F0",
	accentBackground: "#17424A",
	warning: "#E0B440",
	warningBackground: "#453814",
	on: "#FFFFFF",
	onBackground: "#A82F45",
};

// Strokes on a grid of 24 × 24, like src/icons.rs.
export const ICONS = {
	escena: "M4 4h16v11H4zM4 19.5h16M10 7l5 2.5-5 2.5z",
	directo: "M14 12a2 2 0 1 1-4 0a2 2 0 1 1 4 0M7.8 7.8a6 6 0 0 0 0 8.4M16.2 7.8a6 6 0 0 1 0 8.4M4.9 4.9a10 10 0 0 0 0 14.2M19.1 4.9a10 10 0 0 1 0 14.2",
	grabar: "M21 12a9 9 0 1 1-18 0a9 9 0 1 1 18 0M15.5 12a3.5 3.5 0 1 1-7 0a3.5 3.5 0 1 1 7 0",
	micro: "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM6 11a6 6 0 0 0 12 0M12 17v4M9 21h6",
	"micro-silencio": "M12 3a3 3 0 0 1 3 3v5a3 3 0 0 1-6 0V6a3 3 0 0 1 3-3zM6 11a6 6 0 0 0 12 0M12 17v4M9 21h6M4 3.5l16 17",
	sonido: "M4 9v6h4l5 4V5L8 9zM16 9a4 4 0 0 1 0 6",
	"sonido-silencio": "M4 9v6h4l5 4V5L8 9zM16 9l5 6M21 9l-5 6",
	fuente: "M2.5 12C5 7.5 8.3 5.5 12 5.5S19 7.5 21.5 12C19 16.5 15.7 18.5 12 18.5S5 16.5 2.5 12zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
	"fuente-oculta": "M2.5 12C5 7.5 8.3 5.5 12 5.5S19 7.5 21.5 12C19 16.5 15.7 18.5 12 18.5S5 16.5 2.5 12zM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0M4 3.5l16 17",
	informacion: "M4 12V4h8l8.5 8.5-8 8zM8.5 8.5h.01",
};

/** The picture of a key. The icon leaves the lower part free for the title. */
export function drawKey(icon, color, background) {
	return (
		`<svg xmlns="http://www.w3.org/2000/svg" width="144" height="144" viewBox="0 0 144 144">` +
		`<rect width="144" height="144" fill="${background}"/>` +
		`<path transform="translate(38 14) scale(2.85)" d="${ICONS[icon]}" fill="none" stroke="${color}" ` +
		`stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`
	);
}

const TEXTS = {
	es: {
		choose: "Elige una",
		stream: "Directo",
		starting: "Conectando",
		reconnecting: "Reconecta",
		ending: "Terminando",
		record: "Grabar",
		saving: "Guardando",
		microphone: "Micro",
		desktop: "Sonido",
		channel: "Título",
		hold: "Mantén pulsado",
	},
	en: {
		choose: "Choose one",
		stream: "Go live",
		starting: "Connecting",
		reconnecting: "Reconnect",
		ending: "Ending",
		record: "Record",
		saving: "Saving",
		microphone: "Mic",
		desktop: "Sound",
		channel: "Title",
		hold: "Keep pressing",
	},
};

export const textsFor = (language) => TEXTS[language === "es" ? "es" : "en"];

/** The title of a key, in up to two lines: the Stream Deck does not split them. */
export function wrap(text, width = 10) {
	const letters = (part) => [...part];
	const cut = (part) => (letters(part).length > width ? letters(part).slice(0, width - 1).join("") + "…" : part);
	const words = text.trim().split(/\s+/);
	let first = words.shift() ?? "";
	while (words.length && letters(`${first} ${words[0]}`).length <= width) first += ` ${words.shift()}`;
	if (!words.length && letters(first).length > width) {
		// A single long word goes on in the second line.
		return `${letters(first).slice(0, width).join("")}\n${cut(letters(first).slice(width).join(""))}`;
	}
	return words.length ? `${cut(first)}\n${cut(words.join(" "))}` : first;
}

/** 5:07, or 1:02:03 from the first hour. */
export function clock(since, now) {
	const seconds = Math.max(0, Math.floor((now - since) / 1000));
	const two = (value) => String(value).padStart(2, "0");
	const [hours, minutes] = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60];
	return hours ? `${hours}:${two(minutes)}:${two(seconds % 60)}` : `${minutes}:${two(seconds % 60)}`;
}

const currentScene = (state) => state.scenes.find((scene) => scene.name === state.scene);

function sourceShows(source, canvas) {
	if (canvas === "horizontal") return source.h;
	if (canvas === "vertical") return source.v;
	return source.h || source.v;
}

const soundOf = (settings) => (settings.sound === "desktop" ? "desktop" : "microphone");

/** Whether the channel already has everything the key would put. */
export function channelMatches(channel, settings) {
	const tags = tagsOf(settings);
	const same = (a, b) => a.join("\n").toLowerCase() === b.join("\n").toLowerCase();
	if (!channel || !changesChannel(settings)) return false;
	return (
		(!settings.title?.trim() || settings.title.trim() === channel.title) &&
		(!settings.category?.id || settings.category.id === channel.category.id) &&
		(!tags.length || same(tags, channel.tags))
	);
}

const tagsOf = (settings) => (settings.tags ?? "").split(/[\s,]+/).filter(Boolean);
const changesChannel = (settings) =>
	Boolean(settings.title?.trim() || settings.category?.id || tagsOf(settings).length);

/**
 * How a key looks: its icon, its colours, its title and its state (0 or 1).
 * Without SharkStream (`state` null) every key is dim.
 */
export function look(kind, settings, state, texts, now) {
	const plain = (icon, title) => ({ icon, color: COLORS.text, background: COLORS.background, title, state: 0 });
	const dim = (icon, title) => ({ ...plain(icon, title), color: COLORS.dim });
	const lit = (icon, title) => ({
		icon,
		color: COLORS.accent,
		background: COLORS.accentBackground,
		title,
		state: 1,
	});
	const busy = (icon, title) => ({
		icon,
		color: COLORS.warning,
		background: COLORS.warningBackground,
		title,
		state: 1,
	});
	const red = (icon, title) => ({ icon, color: COLORS.on, background: COLORS.onBackground, title, state: 1 });

	switch (kind) {
		case "scene": {
			if (!settings.scene) return dim("escena", wrap(texts.choose));
			const title = wrap(settings.scene);
			if (!state?.scenes.some((scene) => scene.name === settings.scene)) return dim("escena", title);
			return state.scene === settings.scene ? lit("escena", title) : plain("escena", title);
		}
		case "stream": {
			const { state: phase, since } = state?.stream ?? {};
			if (!state) return dim("directo", texts.stream);
			if (phase === "on") return red("directo", clock(since, now));
			if (phase === "starting") return busy("directo", texts.starting);
			if (phase === "reconnecting") return busy("directo", texts.reconnecting);
			if (phase === "ending") return { ...busy("directo", texts.ending), state: 0 };
			return plain("directo", texts.stream);
		}
		case "record": {
			const { state: phase, since } = state?.recording ?? {};
			if (!state) return dim("grabar", texts.record);
			if (phase === "on") return red("grabar", clock(since, now));
			if (phase === "ending") return { ...busy("grabar", texts.saving), state: 0 };
			return plain("grabar", texts.record);
		}
		case "mute": {
			const sound = soundOf(settings);
			const icon = sound === "desktop" ? "sonido" : "micro";
			if (!state) return dim(icon, texts[sound]);
			return state.muted[sound] ? red(`${icon}-silencio`, texts[sound]) : plain(icon, texts[sound]);
		}
		case "source": {
			if (!settings.source) return dim("fuente", wrap(texts.choose));
			const title = wrap(settings.source);
			const source = state && currentScene(state)?.sources.find((source) => source.name === settings.source);
			if (!source) return dim("fuente", title);
			return sourceShows(source, settings.canvas) ? lit("fuente", title) : plain("fuente-oculta", title);
		}
		case "channel": {
			const title = wrap(settings.category?.name || settings.title?.trim() || texts.channel);
			if (!state?.channel || !changesChannel(settings)) return dim("informacion", title);
			return channelMatches(state.channel, settings) ? lit("informacion", title) : plain("informacion", title);
		}
		default:
			return dim("escena", "");
	}
}

/**
 * What to ask SharkStream when a key is pressed, or null if the key is not set
 * up. `on` is what a multi-action chose; without it, the other way round.
 */
export function command(kind, settings, on) {
	switch (kind) {
		case "scene":
			return settings.scene ? { do: "scene", name: settings.scene } : null;
		case "stream":
			return { do: "stream", on };
		case "record":
			return { do: "record", on };
		case "mute":
			return { do: "mute", sound: soundOf(settings), on };
		case "source":
			return settings.source
				? { do: "source", name: settings.source, canvas: settings.canvas ?? "both", on }
				: null;
		case "channel": {
			if (!changesChannel(settings)) return null;
			const tags = tagsOf(settings);
			return {
				do: "channel",
				title: settings.title?.trim() || undefined,
				category: settings.category?.id ? settings.category : undefined,
				tags: tags.length ? tags : undefined,
			};
		}
		default:
			return null;
	}
}

/**
 * Whether the key has to be held for this press to count: going live and ending
 * the stream, unless the key says otherwise. Cancelling while it connects does not.
 */
export function needsHolding(kind, settings, state) {
	return kind === "stream" && settings.hold !== false && state?.stream.state !== "starting";
}
