//! The Twitch account: connecting it, keeping the session alive and asking
//! for what the stream needs.
//!
//! There is no server of ours in between: the application talks to Twitch
//! from the computer of each person. It connects with the device code flow,
//! the one Twitch gives to public applications (without a secret): the
//! application shows a code, the person approves it on the Twitch website and
//! the application receives the session. The session (its tokens) is kept in
//! `twitch.dat` in the data folder, locked to the Windows account.
//!
//! Everything that goes to the network runs on its own thread; the results
//! arrive as [`Event`]s, which the window collects with [`Twitch::events`].
//!
//! - `channel.rs`: the title, the category and the tags of the channel.
//! - `activity.rs`: the follows, subscriptions, bits… as they happen.

pub mod activity;
pub mod channel;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::i18n::{tr, trf};
use crate::{log, paths, secret};
use activity::{Activity, Listening};
use channel::{Category, Channel};

/// The identifier of SharkStream at Twitch. It is public: it names the
/// application, it does not open anything by itself.
pub const CLIENT_ID: &str = "03w8r6vf3mg7ua4v9s6652pvr62n8p";

/// What SharkStream asks to be allowed to do: read the stream key, change the
/// title and category, read and write in the chat (these two, for a next step),
/// and know of new followers, subscriptions, bits and redemptions.
const SCOPES: &str = "channel:read:stream_key channel:manage:broadcast user:read:chat user:write:chat \
    moderator:read:followers channel:read:subscriptions bits:read channel:read:redemptions";

/// Where Twitch is.
struct Places {
    /// The accounts: codes, sessions.
    id: String,
    /// The API.
    helix: String,
    /// What happens in the channel, as it happens.
    events: String,
}

fn places() -> &'static Places {
    static PLACES: OnceLock<Places> = OnceLock::new();
    PLACES.get_or_init(|| {
        // Only while developing: a pretend Twitch («127.0.0.1:8200»). The
        // published application never sends the session anywhere else.
        #[cfg(debug_assertions)]
        if let Ok(server) = std::env::var("SHARKSTREAM_TWITCH") {
            return Places {
                id: format!("http://{server}/oauth2"),
                helix: format!("http://{server}/helix"),
                events: format!("ws://{server}/ws"),
            };
        }
        Places {
            id: "https://id.twitch.tv/oauth2".into(),
            helix: "https://api.twitch.tv/helix".into(),
            events: "wss://eventsub.wss.twitch.tv/ws".into(),
        }
    })
}

/// What happened with the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// To connect, the person must enter `code` at `page` (which already
    /// carries it, for those who just click).
    Code {
        code: String,
        page: String,
    },
    Connected {
        login: String,
    },
    /// There is no account connected (never was, or the session ended).
    NotConnected,
    /// Connecting failed; the message is for the person.
    Failed(String),
    /// The stream key, or why it could not be obtained.
    StreamKey(Result<String, String>),
    /// How the channel is presented, or why it could not be known.
    Channel(Result<Channel, String>),
    /// The channel was changed from somewhere else (or by SharkStream).
    ChannelChanged,
    /// The change that was asked for was made, or why not.
    ChannelSaved(Result<Channel, String>),
    /// The categories found for a text.
    Categories {
        query: String,
        found: Result<Vec<Category>, String>,
    },
    /// Whether the activity is being followed.
    Listening(Listening),
    /// What has happened in the channel.
    Activity(Vec<Activity>),
}

/// The session at Twitch. Never written to the log.
#[derive(Clone, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
    login: String,
    user_id: String,
}

/// The account, with its threads.
pub struct Twitch {
    sender: Sender<Event>,
    events: Receiver<Event>,
    tokens: Arc<Mutex<Option<Tokens>>>,
    /// Each connection attempt has a number; a newer one (or cancelling)
    /// makes the older one give up.
    attempt: Arc<AtomicU64>,
    /// Each session has a number: what follows the activity ends with its own.
    session: Arc<AtomicU64>,
}

impl Twitch {
    /// Loads the saved session and checks it is still good, in the background.
    pub fn start() -> Twitch {
        let (sender, events) = channel();
        let twitch =
            Twitch { sender, events, tokens: Arc::default(), attempt: Arc::default(), session: Arc::default() };
        let session = twitch.session.clone();
        let tokens = twitch.tokens.clone();
        let sender = twitch.sender.clone();
        std::thread::spawn(move || {
            let Some(saved) = load_tokens() else {
                let _ = sender.send(Event::NotConnected);
                return;
            };
            *lock(&tokens) = Some(saved.clone());
            match validate(&saved.access) {
                Ok(Some(_)) => {}
                // Expired: renewed.
                Ok(None) => match refresh_tokens(&tokens, &saved.access) {
                    Ok(()) => {}
                    Err(Failure::SessionEnded) => {
                        log::warning("La sesión de Twitch caducó: hay que volver a conectar la cuenta");
                        forget(&tokens);
                        let _ = sender.send(Event::NotConnected);
                        return;
                    }
                    // Twitch could not be reached or had a problem of its own: the
                    // session may still be good, and is renewed when it is used.
                    Err(failure) => log::warning(&format!("No se pudo renovar la sesión de Twitch: {failure}")),
                },
                // Without network the session is kept: it is checked again when it is used.
                Err(error) => log::warning(&format!("No se pudo comprobar la sesión de Twitch: {error}")),
            }
            log::info(&format!("Cuenta de Twitch: {}", saved.login));
            let _ = sender.send(Event::Connected { login: saved.login });
            activity::follow(&tokens, &sender, || session.load(Ordering::SeqCst) == 0);
        });
        twitch
    }

    /// What has happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Starts connecting an account: an [`Event::Code`] arrives to show, and
    /// then [`Event::Connected`] or [`Event::Failed`].
    pub fn connect(&self) {
        let attempt = self.attempt.fetch_add(1, Ordering::SeqCst) + 1;
        let current = self.attempt.clone();
        let session = self.session.clone();
        let tokens = self.tokens.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let still_wanted = || current.load(Ordering::SeqCst) == attempt;
            match device_flow(&sender, still_wanted) {
                Ok(Some(new)) => {
                    log::info(&format!("Cuenta de Twitch conectada: {}", new.login));
                    save_tokens(&new);
                    let login = new.login.clone();
                    *lock(&tokens) = Some(new);
                    let mine = session.fetch_add(1, Ordering::SeqCst) + 1;
                    let _ = sender.send(Event::Connected { login });
                    activity::follow(&tokens, &sender, || session.load(Ordering::SeqCst) == mine);
                }
                // Cancelled.
                Ok(None) => {}
                Err(message) => {
                    log::warning(&format!("No se pudo conectar la cuenta de Twitch: {message}"));
                    if still_wanted() {
                        let _ = sender.send(Event::Failed(message));
                    }
                }
            }
        });
    }

    /// Gives up the connection in progress.
    pub fn cancel(&self) {
        self.attempt.fetch_add(1, Ordering::SeqCst);
    }

    /// Forgets the account here and tells Twitch to end the session.
    pub fn disconnect(&self) {
        self.cancel();
        self.session.fetch_add(1, Ordering::SeqCst);
        let old = lock(&self.tokens).take();
        forget(&self.tokens);
        log::info("Cuenta de Twitch desconectada");
        let _ = self.sender.send(Event::NotConnected);
        if let Some(old) = old {
            std::thread::spawn(move || {
                // Best effort: if it fails, the session ends by itself.
                let _ =
                    post_form(&format!("{}/revoke", places().id), &[("client_id", CLIENT_ID), ("token", &old.access)]);
            });
        }
    }

    /// Asks for the stream key: an [`Event::StreamKey`] arrives.
    pub fn request_stream_key(&self) {
        self.ask("No se obtuvo la clave de transmisión", stream_key, Event::StreamKey);
    }

    /// Asks how the channel is presented: an [`Event::Channel`] arrives.
    pub fn request_channel(&self) {
        self.ask("No se leyó la información del canal", channel::load, Event::Channel);
    }

    /// Changes how the channel is presented: an [`Event::ChannelSaved`] arrives.
    pub fn save_channel(&self, new: Channel) {
        let save = move |tokens: &Mutex<Option<Tokens>>| channel::save(tokens, &new).map(|()| new);
        self.ask("No se cambió la información del canal", save, Event::ChannelSaved);
    }

    /// Looks for categories (games): an [`Event::Categories`] arrives.
    pub fn search_categories(&self, query: String) {
        let text = query.clone();
        self.ask(
            "No se pudieron buscar categorías",
            move |tokens| channel::search(tokens, &text),
            move |found| Event::Categories { query, found },
        );
    }

    /// Asks Twitch for something in the background and tells how it went.
    fn ask<T>(
        &self,
        problem: &'static str,
        call: impl FnOnce(&Mutex<Option<Tokens>>) -> Result<T, Failure> + Send + 'static,
        event: impl FnOnce(Result<T, String>) -> Event + Send + 'static,
    ) {
        let tokens = self.tokens.clone();
        let sender = self.sender.clone();
        std::thread::spawn(move || {
            let result = call(&tokens);
            if let Err(error) = &result {
                log::warning(&format!("{problem}: {error}"));
            }
            if matches!(result, Err(Failure::SessionEnded)) {
                forget(&tokens);
                let _ = sender.send(Event::NotConnected);
            }
            let _ = sender.send(event(result.map_err(|failure| failure.message())));
        });
    }
}

fn lock(tokens: &Mutex<Option<Tokens>>) -> std::sync::MutexGuard<'_, Option<Tokens>> {
    tokens.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

// ---- Saved session ----

fn tokens_file() -> std::path::PathBuf {
    paths::data_dir().join("twitch.dat")
}

fn load_tokens() -> Option<Tokens> {
    let locked = std::fs::read(tokens_file()).ok()?;
    let Some(data) = secret::unprotect(&locked) else {
        log::warning("La sesión de Twitch guardada no se pudo abrir");
        return None;
    };
    serde_json::from_slice(&data).ok()
}

fn save_tokens(tokens: &Tokens) {
    let saved = serde_json::to_vec(tokens).ok().and_then(|data| secret::protect(&data)).map(|locked| {
        let file = tokens_file();
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        std::fs::write(file, locked)
    });
    if !matches!(saved, Some(Ok(()))) {
        log::warning("No se pudo guardar la sesión de Twitch: habrá que conectar la cuenta en cada inicio");
    }
}

fn forget(tokens: &Mutex<Option<Tokens>>) {
    *lock(tokens) = None;
    let _ = std::fs::remove_file(tokens_file());
    // And the one left in the folder of the versions before 0.1.3.
    let _ = std::fs::remove_file(paths::old_data_dir().join("twitch.dat"));
}

// ---- Network ----

/// An answer of Twitch: its HTTP status and its body (JSON, or null).
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The text field `name` of the body, if it is there.
    fn text(&self, name: &str) -> Option<String> {
        self.body.get(name).and_then(Value::as_str).map(str::to_string)
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        // The errors of Twitch come with an explanation in the body.
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("SharkStream/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn reply(result: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Reply, String> {
    let mut response = result.map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    Ok(Reply { status, body: serde_json::from_str(&text).unwrap_or(Value::Null) })
}

fn post_form(url: &str, form: &[(&str, &str)]) -> Result<Reply, String> {
    reply(agent().post(url).send_form(form.iter().copied()))
}

/// Why something with the session failed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    /// Twitch could not be reached.
    Network(String),
    /// The session ended: the account has to be connected again.
    SessionEnded,
    /// Twitch said no, for this reason.
    Refused(String),
}

impl Failure {
    fn message(&self) -> String {
        match self {
            Failure::Network(_) => tr(
                "No se pudo hablar con Twitch. Comprueba la conexión a internet.",
                "Twitch could not be reached. Check the internet connection.",
            )
            .to_string(),
            Failure::SessionEnded => tr(
                "La sesión de Twitch terminó. Vuelve a conectar la cuenta en Ajustes.",
                "The Twitch session ended. Connect the account again in Settings.",
            )
            .to_string(),
            Failure::Refused(reason) => trf("Twitch respondió: {}", "Twitch answered: {}", &[reason]),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Network(error) => write!(formatter, "sin conexión ({error})"),
            Failure::SessionEnded => write!(formatter, "sesión terminada"),
            Failure::Refused(reason) => write!(formatter, "rechazado ({reason})"),
        }
    }
}

/// Who a token belongs to and what it allows.
struct Owner {
    login: String,
    user_id: String,
    scopes: Vec<String>,
}

/// Who the token belongs to; `Ok(None)` if it expired or was revoked.
fn validate(access: &str) -> Result<Option<Owner>, String> {
    let url = format!("{}/validate", places().id);
    let reply = reply(agent().get(&url).header("Authorization", format!("OAuth {access}")).call())?;
    if reply.status == 401 {
        return Ok(None);
    }
    if !reply.ok() {
        return Err(format!("estado {}", reply.status));
    }
    match (reply.text("login"), reply.text("user_id")) {
        (Some(login), Some(user_id)) => {
            let scopes = reply.body.get("scopes").and_then(Value::as_array).into_iter().flatten();
            let scopes = scopes.filter_map(Value::as_str).map(str::to_string).collect();
            Ok(Some(Owner { login, user_id, scopes }))
        }
        _ => Err("respuesta sin usuario".into()),
    }
}

/// Renews the session whose token `expired`, with its refresh token. Each one
/// works only once, so two threads never do it at a time: the second one finds
/// the session already renewed.
fn refresh_tokens(tokens: &Mutex<Option<Tokens>>, expired: &str) -> Result<(), Failure> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(current) = lock(tokens).clone() else { return Err(Failure::SessionEnded) };
    if current.access != expired {
        return Ok(());
    }
    let reply = post_form(
        &format!("{}/token", places().id),
        &[("client_id", CLIENT_ID), ("grant_type", "refresh_token"), ("refresh_token", &current.refresh)],
    )
    .map_err(Failure::Network)?;
    let (Some(access), Some(refresh)) = (reply.text("access_token"), reply.text("refresh_token")) else {
        return Err(if reply.status == 400 || reply.status == 401 {
            Failure::SessionEnded
        } else {
            Failure::Refused(reply.text("message").unwrap_or_else(|| format!("estado {}", reply.status)))
        });
    };
    let renewed = Tokens { access, refresh, ..current };
    let mut tokens = lock(tokens);
    // Disconnected, or another account connected, in the meantime: this one is not kept.
    if tokens.as_ref().is_some_and(|tokens| tokens.access == expired) {
        save_tokens(&renewed);
        *tokens = Some(renewed);
    }
    log::info("Sesión de Twitch renovada");
    Ok(())
}

/// Calls the API of Twitch with the session, renewing it once if it expired.
fn with_session(
    tokens: &Mutex<Option<Tokens>>,
    call: impl Fn(&Tokens) -> Result<Reply, String>,
) -> Result<Reply, Failure> {
    for first_time in [true, false] {
        let Some(current) = lock(tokens).clone() else { return Err(Failure::SessionEnded) };
        let reply = call(&current).map_err(Failure::Network)?;
        if reply.status != 401 {
            return if reply.ok() {
                Ok(reply)
            } else {
                Err(Failure::Refused(reply.text("message").unwrap_or_else(|| format!("estado {}", reply.status))))
            };
        }
        if first_time {
            refresh_tokens(tokens, &current.access)?;
        }
    }
    Err(Failure::SessionEnded)
}

/// Reads something of the API. `query` is given the identifier of the user.
fn helix_get(
    tokens: &Mutex<Option<Tokens>>,
    path: &str,
    query: impl Fn(&str) -> Vec<(&'static str, String)>,
) -> Result<Reply, Failure> {
    with_session(tokens, |current| {
        let request = agent().get(format!("{}/{path}", places().helix)).query_pairs(query(&current.user_id));
        reply(signed(request, current).call())
    })
}

/// A request with what the API wants to know: who asks.
fn signed<Any>(request: ureq::RequestBuilder<Any>, tokens: &Tokens) -> ureq::RequestBuilder<Any> {
    request.header("Authorization", format!("Bearer {}", tokens.access)).header("Client-Id", CLIENT_ID)
}

fn stream_key(tokens: &Mutex<Option<Tokens>>) -> Result<String, Failure> {
    let reply = helix_get(tokens, "streams/key", |user| vec![("broadcaster_id", user.to_string())])?;
    parse_stream_key(&reply.body).ok_or_else(|| Failure::Refused("respuesta sin clave".into()))
}

fn parse_stream_key(body: &Value) -> Option<String> {
    body.get("data")?.get(0)?.get("stream_key")?.as_str().filter(|key| !key.is_empty()).map(str::to_string)
}

// ---- Connecting: the device code flow ----

/// The code Twitch gives to show to the person.
#[derive(Debug, PartialEq, Eq)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    page: String,
    expires_in: u64,
    interval: u64,
}

fn parse_device_code(body: &Value) -> Option<DeviceCode> {
    let text = |name: &str| body.get(name).and_then(Value::as_str).map(str::to_string);
    let number = |name: &str| body.get(name).and_then(Value::as_u64);
    Some(DeviceCode {
        device_code: text("device_code")?,
        user_code: text("user_code")?,
        page: text("verification_uri")?,
        expires_in: number("expires_in").unwrap_or(1800),
        interval: number("interval").unwrap_or(5).max(1),
    })
}

/// What one look at the token says while the person approves.
#[derive(Debug, PartialEq, Eq)]
enum Poll {
    Approved {
        access: String,
        refresh: String,
    },
    Waiting,
    /// Asked to look less often.
    SlowDown,
    Expired,
    Declined,
    Error(String),
}

fn parse_poll(status: u16, body: &Value) -> Poll {
    if let (Some(access), Some(refresh)) =
        (body.get("access_token").and_then(Value::as_str), body.get("refresh_token").and_then(Value::as_str))
    {
        return Poll::Approved { access: access.to_string(), refresh: refresh.to_string() };
    }
    let message = body.get("message").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
    if message.contains("pending") {
        Poll::Waiting
    } else if message.contains("slow_down") || message.contains("slow down") {
        Poll::SlowDown
    } else if message.contains("denied") || message.contains("declined") {
        Poll::Declined
    } else if message.contains("expired") || message.contains("invalid device code") {
        Poll::Expired
    } else {
        Poll::Error(if message.is_empty() { format!("estado {status}") } else { message })
    }
}

/// Connects an account. `Ok(None)` if `still_wanted` stopped being true.
fn device_flow(sender: &Sender<Event>, still_wanted: impl Fn() -> bool) -> Result<Option<Tokens>, String> {
    let network = |error: String| {
        log::warning(&format!("Twitch: {error}"));
        tr(
            "No se pudo hablar con Twitch. Comprueba la conexión a internet.",
            "Twitch could not be reached. Check the internet connection.",
        )
        .to_string()
    };
    let reply = post_form(&format!("{}/device", places().id), &[("client_id", CLIENT_ID), ("scopes", SCOPES)])
        .map_err(network)?;
    let Some(device) = parse_device_code(&reply.body) else {
        let reason = reply.text("message").unwrap_or_else(|| format!("estado {}", reply.status));
        return Err(trf("Twitch no dio un código: {}", "Twitch gave no code: {}", &[&reason]));
    };
    let _ = sender.send(Event::Code { code: device.user_code.clone(), page: device.page.clone() });

    let deadline = Instant::now() + Duration::from_secs(device.expires_in);
    let mut interval = device.interval;
    loop {
        // Waits in small steps, so cancelling is noticed at once.
        let wake = Instant::now() + Duration::from_secs(interval);
        while Instant::now() < wake {
            if !still_wanted() {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        if Instant::now() > deadline {
            return Err(expired_message());
        }
        let reply = post_form(
            &format!("{}/token", places().id),
            &[
                ("client_id", CLIENT_ID),
                ("scopes", SCOPES),
                ("device_code", &device.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .map_err(network)?;
        match parse_poll(reply.status, &reply.body) {
            Poll::Approved { access, refresh } => {
                let owner = validate(&access).map_err(network)?.ok_or_else(|| {
                    tr("Twitch no aceptó la sesión nueva.", "Twitch did not accept the new session.").to_string()
                })?;
                return Ok(Some(Tokens { access, refresh, login: owner.login, user_id: owner.user_id }));
            }
            Poll::Waiting => {}
            Poll::SlowDown => interval += 5,
            Poll::Expired => return Err(expired_message()),
            Poll::Declined => {
                return Err(tr("Se rechazó el permiso en Twitch.", "The permission was declined on Twitch.").to_string())
            }
            Poll::Error(reason) => {
                return Err(trf("Twitch respondió: {}", "Twitch answered: {}", &[&reason]));
            }
        }
    }
}

fn expired_message() -> String {
    tr("El código caducó antes de aprobarlo. Prueba otra vez.", "The code expired before it was approved. Try again.")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_device_code() {
        let body = json!({
            "device_code": "abc",
            "expires_in": 1800,
            "interval": 5,
            "user_code": "ABCDEFGH",
            "verification_uri": "https://www.twitch.tv/activate?public=true&device-code=ABCDEFGH"
        });
        let code = parse_device_code(&body).expect("código");
        assert_eq!(code.user_code, "ABCDEFGH");
        assert_eq!(code.interval, 5);
        assert!(code.page.contains("activate"));
        assert_eq!(parse_device_code(&json!({"status": 400, "message": "invalid client"})), None);
    }

    #[test]
    fn understands_the_answers_while_waiting() {
        assert_eq!(parse_poll(400, &json!({"status": 400, "message": "authorization_pending"})), Poll::Waiting);
        assert_eq!(parse_poll(400, &json!({"status": 400, "message": "slow_down"})), Poll::SlowDown);
        assert_eq!(parse_poll(400, &json!({"status": 400, "message": "invalid device code"})), Poll::Expired);
        assert_eq!(parse_poll(400, &json!({"status": 400, "message": "access_denied"})), Poll::Declined);
        assert_eq!(
            parse_poll(200, &json!({"access_token": "a", "refresh_token": "r", "expires_in": 14400})),
            Poll::Approved { access: "a".into(), refresh: "r".into() }
        );
        assert_eq!(parse_poll(500, &json!(null)), Poll::Error("estado 500".into()));
    }

    #[test]
    fn reads_the_stream_key() {
        assert_eq!(parse_stream_key(&json!({"data": [{"stream_key": "live_1_abc"}]})), Some("live_1_abc".into()));
        assert_eq!(parse_stream_key(&json!({"data": []})), None);
        assert_eq!(parse_stream_key(&json!({"error": "Unauthorized"})), None);
    }
}
