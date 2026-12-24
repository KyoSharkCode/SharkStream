// A small WebSocket server, for the tests: short texts and nothing else.

import { createHash } from "node:crypto";
import { createServer } from "node:http";

const frame = (text) => {
	const body = Buffer.from(text);
	const head = body.length < 126 ? [0x81, body.length] : [0x81, 126, body.length >> 8, body.length & 255];
	return Buffer.concat([Buffer.from(head), body]);
};

/** Listens on a free port and keeps what arrives, until it is asked for. */
export class Server {
	#server = createServer();
	#socket = null;
	#arrived = [];
	#waiting = [];

	static async start() {
		const server = new Server();
		server.#server.on("upgrade", (request, socket) => server.#accept(request, socket));
		await new Promise((resolve) => server.#server.listen(0, "127.0.0.1", resolve));
		return server;
	}

	get port() {
		return this.#server.address().port;
	}

	#accept(request, socket) {
		const key = request.headers["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
		const accept = createHash("sha1").update(key).digest("base64");
		socket.write(
			"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
				`Sec-WebSocket-Accept: ${accept}\r\n\r\n`,
		);
		this.#socket = socket;
		let pending = Buffer.alloc(0);
		socket.on("error", () => {});
		socket.on("data", (data) => {
			pending = Buffer.concat([pending, data]);
			while (pending.length >= 6) {
				let [length, at] = [pending[1] & 127, 2];
				if (length === 126) [length, at] = [pending.readUInt16BE(2), 4];
				if (pending.length < at + 4 + length) return;
				const mask = pending.subarray(at, at + 4);
				const body = pending.subarray(at + 4, at + 4 + length).map((byte, i) => byte ^ mask[i % 4]);
				if ((pending[0] & 15) === 1) this.#take(JSON.parse(Buffer.from(body).toString()));
				pending = pending.subarray(at + 4 + length);
			}
		});
	}

	#take(message) {
		const index = this.#waiting.findIndex(({ wanted }) => wanted(message));
		if (index < 0) this.#arrived.push(message);
		else this.#waiting.splice(index, 1)[0].resolve(message);
	}

	/** The first message that is `wanted`, from the ones that came or the ones to come. */
	next(wanted, what = "message") {
		const index = this.#arrived.findIndex(wanted);
		if (index >= 0) return Promise.resolve(this.#arrived.splice(index, 1)[0]);
		return new Promise((resolve, reject) => {
			const timer = setTimeout(() => reject(new Error(`it did not arrive: ${what}`)), 8000);
			this.#waiting.push({
				wanted,
				resolve: (message) => {
					clearTimeout(timer);
					resolve(message);
				},
			});
		});
	}

	/** Forgets what came until now. */
	clear() {
		this.#arrived = [];
	}

	get arrived() {
		return this.#arrived;
	}

	send(message) {
		this.#socket.write(frame(JSON.stringify(message)));
	}

	drop() {
		this.#socket?.destroy();
		this.#socket = null;
	}

	close() {
		this.drop();
		this.#server.close();
	}
}
