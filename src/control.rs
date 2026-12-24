//! The control from outside: the Stream Deck plugin (`streamdeck/`) talks to
//! SharkStream over a WebSocket that only listens on this computer.
//!
//! Each time it starts, a free port and a new key are chosen and left in
//! `control.json`, in the data folder, which only the person's own programs can
//! read. The plugin reads them there and gives the key back in its first
//! message; without it nothing is answered. Web pages are turned away before
//! that, by the `Origin` browsers always send.
//!
//! From then on the plugin gets the state (`State`) each time it changes, and
//! asks for things to be done (`Command`), each answered with how it went. The
//! state never carries the stream key nor anything of the Twitch session.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tungstenite::handshake::server::{ErrorResponse, Request as Handshake, Response};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

use crate::log;

/// Goes up when a plugin and a SharkStream of different versions would not
/// understand each other.
pub const PROTOCOL: u32 = 1;
/// How long a new connection has to say who it is.
const GREETING: Duration = Duration::from_secs(5);
/// How often each connection looks at what there is to send.
const TICK: Duration = Duration::from_millis(40);
const MAX_CONNECTIONS: usize = 8;
const MAX_MESSAGE: usize = 64 * 1024;

/// What the plugin is told.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct State {
    pub scenes: Vec<Scene>,
    /// The name of the scene shown.
    pub scene: String,
    pub stream: Progress,
    pub recording: Progress,
    pub muted: Muted,
    /// Nothing without a Twitch account, or until it is read.
    pub channel: Option<Channel>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Scene {
    pub name: String,
    pub sources: Vec<Source>,
}

/// A source, and on which canvases it shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Source {
    pub name: String,
    pub h: bool,
    pub v: bool,
}

/// How a stream or a recording is going.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Progress {
    pub state: Phase,
    /// When it began, in milliseconds since 1970.
    pub since: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Off,
    Starting,
    On,
    Reconnecting,
    Ending,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Muted {
    pub desktop: bool,
    pub microphone: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Channel {
    pub title: String,
    pub category: Category,
    pub tags: Vec<String>,
}

/// Something the plugin asks for. Where there is an `on`, leaving it out means
/// «the other way round».
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    Scene {
        name: String,
    },
    /// Shows or hides a source of the scene shown.
    Source {
        name: String,
        #[serde(default)]
        canvas: Canvases,
        on: Option<bool>,
    },
    Mute {
        sound: Sound,
        on: Option<bool>,
    },
    Record {
        on: Option<bool>,
    },
    Stream {
        on: Option<bool>,
    },
    /// Changes the stream information; what is left out stays as it is.
    Channel {
        title: Option<String>,
        category: Option<Category>,
        tags: Option<Vec<String>>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Canvases {
    #[default]
    Both,
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sound {
    Desktop,
    Microphone,
}

/// A command with the way to answer it.
#[derive(Debug)]
pub struct Request {
    pub command: Command,
    id: u64,
    to: Sender<String>,
}

impl Request {
    /// Tells the plugin how it went: done, or why not.
    pub fn answer(self, result: Result<(), String>) {
        // The plugin may have gone meanwhile.
        let _ = self.to.send(done(self.id, result));
    }
}

fn done(id: u64, result: Result<(), String>) -> String {
    match result {
        Ok(()) => json!({"type": "done", "id": id, "ok": true}),
        Err(error) => json!({"type": "done", "id": id, "ok": false, "error": error}),
    }
    .to_string()
}

struct Client {
    number: u64,
    /// The version of its plugin.
    version: String,
    to: Sender<String>,
}

/// What the threads of the connections share.
struct Shared {
    key: String,
    stop: AtomicBool,
    /// Connections open, whether they gave the key or not.
    open: AtomicU64,
    /// The last state, already written as the plugin gets it.
    state: Mutex<String>,
    clients: Mutex<Vec<Client>>,
    requests: Sender<Request>,
    /// Wakes the window up, which is the one that does things.
    wake: Box<dyn Fn() + Send + Sync>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The control while it is on; dropping it closes everything.
pub struct Control {
    shared: Arc<Shared>,
    requests: Receiver<Request>,
    file: PathBuf,
    published: State,
}

impl Control {
    /// Starts listening and leaves in `file` where, and with which key.
    pub fn start(file: &Path, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Control> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let key = new_key()?;
        save(file, &json!({"port": port, "key": key, "protocol": PROTOCOL}).to_string())?;

        let (to, requests) = channel();
        let published = State::default();
        let shared = Arc::new(Shared {
            key,
            stop: AtomicBool::new(false),
            open: AtomicU64::new(0),
            state: Mutex::new(state_message(&published)),
            clients: Mutex::default(),
            requests: to,
            wake: Box::new(wake),
        });
        let listening = shared.clone();
        std::thread::spawn(move || listen(&listener, &listening));
        Ok(Control { shared, requests, file: file.to_path_buf(), published })
    }

    /// What has been asked since the last time.
    pub fn requests(&self) -> Vec<Request> {
        self.requests.try_iter().collect()
    }

    /// The version of each plugin connected.
    pub fn plugins(&self) -> Vec<String> {
        lock(&self.shared.clients).iter().map(|client| client.version.clone()).collect()
    }

    /// Tells the plugins how things are, if something changed.
    pub fn publish(&mut self, state: State) {
        if state == self.published {
            return;
        }
        let message = state_message(&state);
        self.published = state;
        // A connection being greeted gets this state or the one before, and then this one.
        let clients = lock(&self.shared.clients);
        *lock(&self.shared.state) = message.clone();
        for client in clients.iter() {
            let _ = client.to.send(message.clone());
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let _ = std::fs::remove_file(&self.file);
    }
}

fn state_message(state: &State) -> String {
    json!({"type": "state", "state": state}).to_string()
}

fn new_key() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Written aside and then put in place: the plugin never reads half a file.
fn save(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = file.with_extension("json.tmp");
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, file)
}

fn listen(listener: &TcpListener, shared: &Arc<Shared>) {
    let mut number = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                if shared.open.load(Ordering::Relaxed) >= MAX_CONNECTIONS as u64 {
                    continue;
                }
                number += 1;
                shared.open.fetch_add(1, Ordering::Relaxed);
                let shared = shared.clone();
                std::thread::spawn(move || {
                    attend(stream, number, &shared);
                    lock(&shared.clients).retain(|client| client.number != number);
                    shared.open.fetch_sub(1, Ordering::Relaxed);
                    (shared.wake)();
                });
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(error) => {
                log::warning(&format!("Control: no se pudo aceptar una conexión ({error})"));
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

/// Browsers always say which page a connection comes from; the plugin does not.
#[allow(clippy::result_large_err)] // The type is the one tungstenite asks for.
fn not_a_web_page(request: &Handshake, response: Response) -> Result<Response, ErrorResponse> {
    if request.headers().contains_key("origin") {
        let mut refusal = ErrorResponse::new(None);
        *refusal.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
        return Err(refusal);
    }
    Ok(response)
}

/// A connection, from its greeting to its end.
fn attend(stream: TcpStream, number: u64, shared: &Shared) {
    // On Windows an accepted connection is as its listener: without waiting.
    let ready = stream
        .set_nonblocking(false)
        .and_then(|()| stream.set_read_timeout(Some(GREETING)))
        .and_then(|()| stream.set_write_timeout(Some(GREETING)))
        .and_then(|()| stream.set_nodelay(true));
    if ready.is_err() {
        return;
    }
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    let Ok(mut socket) = tungstenite::accept_hdr_with_config(stream, not_a_web_page, Some(config)) else { return };
    let Some(version) = greeting(&mut socket, &shared.key) else {
        let _ = socket.close(None);
        let _ = socket.flush();
        return;
    };
    log::info(&format!("Control: plugin {version} conectado"));

    let (to, outgoing) = channel();
    {
        let mut clients = lock(&shared.clients);
        let _ = to.send(json!({"type": "welcome", "protocol": PROTOCOL}).to_string());
        let _ = to.send(lock(&shared.state).clone());
        clients.push(Client { number, version, to: to.clone() });
    }
    (shared.wake)();
    if socket.get_ref().set_read_timeout(Some(TICK)).is_err() {
        return;
    }
    while !shared.stop.load(Ordering::Relaxed) {
        for message in outgoing.try_iter() {
            if socket.send(Message::text(message)).is_err() {
                return;
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => match parse(&text) {
                Ok((id, command)) => {
                    let _ = shared.requests.send(Request { command, id, to: to.clone() });
                    (shared.wake)();
                }
                Err(id) => {
                    log::warning("Control: petición que no se entiende");
                    let _ = to.send(done(id, Err("petición no válida".into())));
                }
            },
            Ok(_) => {}
            Err(tungstenite::Error::Io(error))
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => {
                log::info("Control: plugin desconectado");
                return;
            }
        }
    }
    let _ = socket.close(None);
    let _ = socket.flush();
}

/// Waits for the first message: the key, and the version of the plugin.
fn greeting(socket: &mut WebSocket<TcpStream>, key: &str) -> Option<String> {
    let since = Instant::now();
    while since.elapsed() < GREETING {
        match socket.read().ok()? {
            Message::Text(text) => {
                let hello: Value = serde_json::from_str(&text).ok()?;
                let given = hello.get("key").and_then(Value::as_str)?;
                if hello.get("type").and_then(Value::as_str) != Some("hello") || given != key {
                    log::warning("Control: conexión sin la clave, rechazada");
                    return None;
                }
                let version = hello.get("version").and_then(Value::as_str).unwrap_or("?");
                return Some(version.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').take(20).collect());
            }
            Message::Close(_) => return None,
            _ => {}
        }
    }
    None
}

/// The number and the command of a message; if it is not one, its number.
fn parse(text: &str) -> Result<(u64, Command), u64> {
    let value: Value = serde_json::from_str(text).map_err(|_| 0u64)?;
    let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
    serde_json::from_value(value).map(|command| (id, command)).map_err(|_| id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tungstenite::client::IntoClientRequest;

    struct Plugin(WebSocket<TcpStream>);

    impl Plugin {
        fn connect(control: &Control, key: Option<&str>) -> Plugin {
            let there: Value = serde_json::from_str(&std::fs::read_to_string(&control.file).unwrap()).unwrap();
            let port = there["port"].as_u64().unwrap() as u16;
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let (mut socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}/"), stream).unwrap();
            let key = key.unwrap_or(there["key"].as_str().unwrap());
            let hello = json!({"type": "hello", "key": key, "version": "1.2.3"});
            socket.send(Message::text(hello.to_string())).unwrap();
            Plugin(socket)
        }

        fn next(&mut self) -> Option<Value> {
            loop {
                match self.0.read().ok()? {
                    Message::Text(text) => return serde_json::from_str(&text).ok(),
                    Message::Close(_) => return None,
                    _ => {}
                }
            }
        }
    }

    fn start(name: &str) -> Control {
        let folder = std::env::temp_dir().join(format!("sharkstream-control-{name}-{}", std::process::id()));
        Control::start(&folder.join("control.json"), || {}).unwrap()
    }

    fn wait<T>(mut ready: impl FnMut() -> Option<T>) -> T {
        for _ in 0..200 {
            if let Some(value) = ready() {
                return value;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("no llegó");
    }

    #[test]
    fn a_plugin_gets_the_state_and_its_answers() {
        let mut control = start("normal");
        let mut plugin = Plugin::connect(&control, None);
        assert_eq!(plugin.next().unwrap()["type"], "welcome");
        assert_eq!(plugin.next().unwrap()["state"]["scene"], "");
        assert_eq!(control.plugins(), ["1.2.3"]);

        let state = State { scene: "Juego".into(), ..State::default() };
        control.publish(state.clone());
        control.publish(state);
        let told = plugin.next().unwrap();
        assert_eq!((&told["state"]["scene"], &told["state"]["stream"]["state"]), (&json!("Juego"), &json!("off")));

        plugin.0.send(Message::text(r#"{"id": 7, "do": "scene", "name": "Pausa"}"#)).unwrap();
        let request = wait(|| control.requests().pop());
        assert_eq!(request.command, Command::Scene { name: "Pausa".into() });
        request.answer(Err("no existe".into()));
        // The same state was not sent twice: the answer comes next.
        assert_eq!(plugin.next().unwrap(), json!({"type": "done", "id": 7, "ok": false, "error": "no existe"}));

        plugin.0.send(Message::text(r#"{"id": 8, "do": "explode"}"#)).unwrap();
        let answer = plugin.next().unwrap();
        assert_eq!((&answer["id"], &answer["ok"]), (&json!(8), &json!(false)));
        assert!(control.requests().is_empty());

        drop(plugin);
        wait(|| control.plugins().is_empty().then_some(()));
    }

    #[test]
    fn without_the_key_there_is_nothing() {
        let control = start("clave");
        let mut plugin = Plugin::connect(&control, Some("0000"));
        assert_eq!(plugin.next(), None);
        assert!(control.plugins().is_empty());
    }

    #[test]
    fn web_pages_are_turned_away() {
        let control = start("web");
        let there: Value = serde_json::from_str(&std::fs::read_to_string(&control.file).unwrap()).unwrap();
        let address = format!("127.0.0.1:{}", there["port"]);
        let mut request = format!("ws://{address}/").into_client_request().unwrap();
        request.headers_mut().insert("origin", "https://example.com".parse().unwrap());
        assert!(tungstenite::client(request, TcpStream::connect(address).unwrap()).is_err());
    }

    #[test]
    fn closing_takes_everything_away() {
        let control = start("cierre");
        let file = control.file.clone();
        let mut plugin = Plugin::connect(&control, None);
        plugin.next();
        plugin.next();
        drop(control);
        assert_eq!(plugin.next(), None);
        assert!(!file.exists());
    }

    #[test]
    fn reads_the_commands() {
        let command = |text: &str| parse(text).map(|(_, command)| command);
        assert_eq!(
            command(r#"{"id":1,"do":"source","name":"Cámara"}"#),
            Ok(Command::Source { name: "Cámara".into(), canvas: Canvases::Both, on: None })
        );
        assert_eq!(
            command(r#"{"id":1,"do":"mute","sound":"microphone","on":true}"#),
            Ok(Command::Mute { sound: Sound::Microphone, on: Some(true) })
        );
        assert_eq!(command(r#"{"id":1,"do":"stream","on":null}"#), Ok(Command::Stream { on: None }));
        assert_eq!(
            command(r#"{"id":1,"do":"channel","title":"Hola"}"#),
            Ok(Command::Channel { title: Some("Hola".into()), category: None, tags: None })
        );
        assert_eq!(command(r#"{"id":3,"do":"mute"}"#), Err(3));
        assert_eq!(command("hola"), Err(0));
    }
}
