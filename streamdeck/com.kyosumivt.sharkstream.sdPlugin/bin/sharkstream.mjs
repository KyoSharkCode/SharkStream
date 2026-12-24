// The connection with SharkStream, on this same computer (src/control.rs is the
// other end). SharkStream leaves in control.json, in its data folder, the port and
// the key of each run; while it is closed, or does not allow the control, there is
// no file, and it is looked for again every two seconds.

import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";

const PROTOCOL = 1;
const RETRY = 2000;
const GREETING = 5000;
/** Going live is answered once Twitch takes the stream, which may take a while. */
const ANSWER = 90000;

function files() {
	const other = process.env.SHARKSTREAM_DATOS;
	if (other) return [join(other, "control.json")];
	const roaming = process.env.APPDATA || join(homedir(), "AppData", "Roaming");
	// The second is the folder of the versions before 0.1.3, still in use if the data could not be moved.
	return [join(roaming, "KyoSumiVT", "SharkStream"), join(roaming, "SharkStream")].map((folder) =>
		join(folder, "control.json"),
	);
}

async function address() {
	for (const file of files()) {
		try {
			const { port, key, protocol } = JSON.parse(await readFile(file, "utf8"));
			if (Number.isInteger(port) && typeof key === "string") return { port, key, protocol };
		} catch {
			// It is not there: SharkStream is closed, or in the other folder.
		}
	}
	return null;
}

export class SharkStream {
	/** The last state, or null without a connection. */
	state = null;
	#version;
	#changed;
	#log;
	#socket = null;
	#waiting = new Map();
	#next = 1;

	/** `changed` is called each time `state` changes. */
	constructor({ version, changed, log }) {
		this.#version = version;
		this.#changed = changed;
		this.#log = log;
	}

	start() {
		void this.#connect();
	}

	/** Asks for something. It fails with the reason SharkStream gives. */
	ask(command) {
		if (!this.state) return Promise.reject(new Error("SharkStream is not connected"));
		const id = this.#next++;
		return new Promise((resolve, reject) => {
			const timer = setTimeout(() => {
				this.#waiting.delete(id);
				reject(new Error("SharkStream did not answer"));
			}, ANSWER);
			this.#waiting.set(id, { resolve, reject, timer });
			this.#socket.send(JSON.stringify({ id, ...command }));
		});
	}

	async #connect() {
		const there = await address();
		if (!there || there.protocol !== PROTOCOL) return this.#later();
		const socket = new WebSocket(`ws://127.0.0.1:${there.port}/`);
		// Something else may have the port of a SharkStream that did not close well.
		const greeting = setTimeout(() => socket.close(), GREETING);
		socket.onopen = () =>
			socket.send(JSON.stringify({ type: "hello", key: there.key, version: this.#version }));
		socket.onmessage = ({ data }) => {
			let message;
			try {
				message = JSON.parse(data);
			} catch {
				return;
			}
			if (message.type === "state") {
				clearTimeout(greeting);
				if (!this.state) this.#log("connected to SharkStream");
				this.#socket = socket;
				this.state = message.state;
				this.#changed();
			} else if (message.type === "done") {
				this.#answered(message);
			}
		};
		// An error is always followed by the closing.
		socket.onerror = () => {};
		socket.onclose = () => {
			clearTimeout(greeting);
			if (this.state) {
				this.#log("SharkStream has gone");
				this.state = null;
				this.#socket = null;
				for (const id of [...this.#waiting.keys()]) {
					this.#answered({ id, ok: false, error: "SharkStream has gone" });
				}
				this.#changed();
			}
			this.#later();
		};
	}

	#answered({ id, ok, error }) {
		const waiting = this.#waiting.get(id);
		if (!waiting) return;
		this.#waiting.delete(id);
		clearTimeout(waiting.timer);
		if (ok) waiting.resolve();
		else waiting.reject(new Error(error));
	}

	#later() {
		setTimeout(() => void this.#connect(), RETRY);
	}
}
