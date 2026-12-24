//! What happens in the channel, as it happens: follows, subscriptions, bits,
//! raids and channel points.
//!
//! Twitch tells it over a WebSocket (EventSub): it welcomes the connection with
//! an identifier, SharkStream asks for each kind of event to be sent to it, and
//! from then on they arrive on their own. If the connection is lost it is made
//! again, and the follows of the meantime are read from the list of followers.
//!
//! The names of the people are only shown: they are neither saved nor logged.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use super::{
    agent, forget, helix_get, lock, places, refresh_tokens, reply, signed, validate, with_session, Event, Failure,
    Tokens,
};
use crate::log;

/// Something that happened in the channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// When, in seconds since 1970.
    pub at: i64,
    /// Who did it; empty if they did not want it known.
    pub who: String,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Follow,
    /// The tier goes from 1 to 3.
    Subscription {
        tier: u8,
    },
    Resubscription {
        tier: u8,
        months: u64,
        message: String,
    },
    Gifts {
        tier: u8,
        total: u64,
    },
    Bits {
        bits: u64,
        message: String,
    },
    Raid {
        viewers: u64,
    },
    Redemption {
        reward: String,
        message: String,
    },
}

/// Whether the activity is being followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listening {
    Connecting,
    Yes,
    /// The connection was lost, and is tried again.
    Retrying,
    /// The account was connected before SharkStream asked for these permissions.
    NeedsPermission,
}

/// What Twitch is asked to tell, with its version.
const KINDS: [(&str, &str); 8] = [
    ("channel.follow", "2"),
    ("channel.subscribe", "1"),
    ("channel.subscription.message", "1"),
    ("channel.subscription.gift", "1"),
    ("channel.cheer", "1"),
    ("channel.raid", "1"),
    ("channel.channel_points_custom_reward_redemption.add", "1"),
    ("channel.update", "2"),
];

const NEEDED: [&str; 4] =
    ["moderator:read:followers", "channel:read:subscriptions", "bits:read", "channel:read:redemptions"];

/// How long Twitch may be silent before the connection is taken for lost.
const KEEPALIVE_SECONDS: u64 = 30;
/// How often it is looked at whether something came, and whether the session is
/// still wanted.
const TICK: Duration = Duration::from_millis(250);

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

// ---- Following ----

/// Follows the activity of the account while `wanted`.
pub(super) fn follow(tokens: &Mutex<Option<Tokens>>, sender: &Sender<Event>, wanted: impl Fn() -> bool) {
    let mut wait = Duration::from_secs(2);
    let _ = sender.send(Event::Listening(Listening::Connecting));
    while wanted() {
        let mut welcomed = false;
        let result = allowed(tokens).and_then(|allowed| {
            if !allowed {
                return Ok(false);
            }
            listen(tokens, sender, &wanted, &mut welcomed).map(|()| true)
        });
        if !wanted() {
            return;
        }
        match result {
            Ok(false) => {
                log::info("La sesión de Twitch no tiene permiso para ver la actividad del canal");
                let _ = sender.send(Event::Listening(Listening::NeedsPermission));
                return;
            }
            Ok(true) => {}
            Err(Failure::SessionEnded) => {
                log::warning("La sesión de Twitch terminó: hay que volver a conectar la cuenta");
                forget(tokens);
                let _ = sender.send(Event::NotConnected);
                return;
            }
            Err(failure) => log::warning(&format!("Actividad de Twitch: {failure}")),
        }
        let _ = sender.send(Event::Listening(Listening::Retrying));
        if welcomed {
            wait = Duration::from_secs(2);
        }
        let until = Instant::now() + wait;
        while wanted() && Instant::now() < until {
            std::thread::sleep(TICK);
        }
        wait = (wait * 2).min(Duration::from_secs(60));
    }
}

/// Whether the session has the permissions the activity needs.
fn allowed(tokens: &Mutex<Option<Tokens>>) -> Result<bool, Failure> {
    for _ in 0..2 {
        let Some(current) = lock(tokens).clone() else { return Err(Failure::SessionEnded) };
        match validate(&current.access).map_err(Failure::Network)? {
            Some(owner) => return Ok(NEEDED.iter().all(|scope| owner.scopes.iter().any(|own| own == scope))),
            None => refresh_tokens(tokens, &current.access)?,
        }
    }
    Err(Failure::SessionEnded)
}

/// One connection, from the welcome until it is lost (or not wanted).
fn listen(
    tokens: &Mutex<Option<Tokens>>,
    sender: &Sender<Event>,
    wanted: &impl Fn() -> bool,
    welcomed: &mut bool,
) -> Result<(), Failure> {
    let (mut socket, mut welcome) =
        open(&format!("{}?keepalive_timeout_seconds={KEEPALIVE_SECONDS}", places().events), wanted)?;
    subscribe(tokens, &welcome.id)?;
    *welcomed = true;
    let _ = sender.send(Event::Listening(Listening::Yes));
    log::info("Actividad de Twitch: en marcha");
    // The last followers: at the start, for the list not to be empty, and
    // after a cut, for none to be missed.
    match recent_followers(tokens) {
        Ok(followers) => drop(sender.send(Event::Activity(followers))),
        Err(failure) => log::warning(&format!("No se leyeron los últimos seguidores: {failure}")),
    }

    // Twitch may repeat a message.
    let mut seen: VecDeque<String> = VecDeque::new();
    let mut heard = Instant::now();
    while wanted() {
        match next(&mut socket)? {
            None => {
                if heard.elapsed() > welcome.silence {
                    return Err(Failure::Network("Twitch dejó de responder".into()));
                }
            }
            Some(message) => {
                heard = Instant::now();
                if message.repeated(&mut seen) {
                    continue;
                }
                match message.kind.as_str() {
                    "notification" => tell(sender, &message),
                    "session_reconnect" => {
                        let url = message.session("reconnect_url").filter(|url| trusted(url));
                        let url = url.ok_or_else(|| Failure::Refused("cambio de conexión sin dirección".into()))?;
                        let (new, new_welcome) = open(&url, wanted)?;
                        // What was still on its way over the old one.
                        while let Ok(Some(message)) = next(&mut socket) {
                            if message.kind == "notification" && !message.repeated(&mut seen) {
                                tell(sender, &message);
                            }
                        }
                        (socket, welcome) = (new, new_welcome);
                    }
                    "revocation" => {
                        let status = message.payload["subscription"]["status"].as_str().unwrap_or("?").to_string();
                        return Err(Failure::Refused(format!("aviso retirado: {status}")));
                    }
                    _ => {}
                }
            }
        }
    }
    let _ = socket.close(None);
    let _ = socket.flush();
    Ok(())
}

fn tell(sender: &Sender<Event>, message: &Incoming) {
    if message.subject == "channel.update" {
        let _ = sender.send(Event::ChannelChanged);
    } else if let Some(activity) = parse_event(&message.subject, &message.payload["event"], message.at) {
        let _ = sender.send(Event::Activity(vec![activity]));
    }
}

/// Only Twitch: the address of the new connection comes in a message.
fn trusted(url: &str) -> bool {
    let twitch = url.strip_prefix("wss://").is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        host.strip_suffix(":443").unwrap_or(host).ends_with(".twitch.tv")
    });
    twitch || (cfg!(debug_assertions) && url.starts_with(&places().events) && url.starts_with("ws://"))
}

/// Asks for each kind of event. One that Twitch refuses (channel points, in a
/// channel without them) does not stop the rest.
fn subscribe(tokens: &Mutex<Option<Tokens>>, session: &str) -> Result<(), Failure> {
    let mut accepted = 0;
    let mut last = None;
    for (kind, version) in KINDS {
        let result = with_session(tokens, |current| {
            let body = json!({
                "type": kind,
                "version": version,
                "condition": condition(kind, &current.user_id),
                "transport": { "method": "websocket", "session_id": session }
            });
            let request = agent().post(format!("{}/eventsub/subscriptions", places().helix));
            reply(signed(request, current).content_type("application/json").send(body.to_string()))
        });
        match result {
            Ok(_) => accepted += 1,
            Err(Failure::Refused(reason)) => {
                log::warning(&format!("Twitch no avisará de {kind}: {reason}"));
                last = Some(Failure::Refused(reason));
            }
            Err(failure) => return Err(failure),
        }
    }
    match last {
        Some(failure) if accepted == 0 => Err(failure),
        _ => Ok(()),
    }
}

fn condition(kind: &str, user: &str) -> Value {
    match kind {
        "channel.follow" => json!({ "broadcaster_user_id": user, "moderator_user_id": user }),
        "channel.raid" => json!({ "to_broadcaster_user_id": user }),
        _ => json!({ "broadcaster_user_id": user }),
    }
}

fn recent_followers(tokens: &Mutex<Option<Tokens>>) -> Result<Vec<Activity>, Failure> {
    let reply = helix_get(tokens, "channels/followers", |user| {
        vec![("broadcaster_id", user.to_string()), ("first", "20".to_string())]
    })?;
    Ok(parse_followers(&reply.body))
}

// ---- The connection ----

/// A message of Twitch.
struct Incoming {
    id: String,
    kind: String,
    /// What a notification is about.
    subject: String,
    at: i64,
    payload: Value,
}

impl Incoming {
    fn parse(text: &str) -> Option<Incoming> {
        let mut value: Value = serde_json::from_str(text).ok()?;
        let field = |name: &str| value["metadata"][name].as_str().unwrap_or_default().to_string();
        Some(Incoming {
            id: field("message_id"),
            kind: field("message_type"),
            subject: field("subscription_type"),
            at: seconds(&field("message_timestamp")).unwrap_or_default(),
            payload: value["payload"].take(),
        })
    }

    fn session(&self, name: &str) -> Option<String> {
        self.payload["session"][name].as_str().map(str::to_string)
    }

    fn repeated(&self, seen: &mut VecDeque<String>) -> bool {
        if seen.contains(&self.id) {
            return true;
        }
        seen.push_back(self.id.clone());
        if seen.len() > 200 {
            seen.pop_front();
        }
        false
    }
}

struct Welcome {
    id: String,
    /// How long without a word means the connection was lost.
    silence: Duration,
}

/// Connects and waits for the welcome.
fn open(url: &str, wanted: &impl Fn() -> bool) -> Result<(Socket, Welcome), Failure> {
    let network = |error: String| Failure::Network(error);
    let mut socket = connect(url).map_err(network)?;
    let until = Instant::now() + Duration::from_secs(15);
    while Instant::now() < until && wanted() {
        let Some(message) = next(&mut socket)? else { continue };
        if message.kind == "session_welcome" {
            let id = message.session("id").ok_or_else(|| Failure::Refused("bienvenida sin sesión".into()))?;
            let seconds = message.payload["session"]["keepalive_timeout_seconds"].as_u64().unwrap_or(KEEPALIVE_SECONDS);
            return Ok((socket, Welcome { id, silence: Duration::from_secs(seconds + 10) }));
        }
    }
    Err(network("sin bienvenida de Twitch".into()))
}

fn connect(url: &str) -> Result<Socket, String> {
    let uri: tungstenite::http::Uri = url.parse().map_err(|_| "dirección no válida".to_string())?;
    let host = uri.host().ok_or("dirección sin servidor")?;
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("ws") { 80 } else { 443 });
    let mut last = "servidor no encontrado".to_string();
    for address in (host, port).to_socket_addrs().map_err(|error| error.to_string())? {
        let stream = match TcpStream::connect_timeout(&address, Duration::from_secs(10)) {
            Ok(stream) => stream,
            Err(error) => {
                last = error.to_string();
                continue;
            }
        };
        let limits = |time| stream.set_read_timeout(Some(time)).and_then(|()| stream.set_write_timeout(Some(time)));
        limits(Duration::from_secs(15)).map_err(|error| error.to_string())?;
        let (socket, _) = tungstenite::client_tls(url, stream).map_err(|error| match error {
            tungstenite::HandshakeError::Failure(error) => error.to_string(),
            tungstenite::HandshakeError::Interrupted(_) => "el servidor no respondió a tiempo".to_string(),
        })?;
        // From now on silence is normal, and reading does not wait for it to end.
        match socket.get_ref() {
            MaybeTlsStream::Plain(stream) => stream.set_nonblocking(true),
            MaybeTlsStream::Rustls(stream) => stream.sock.set_nonblocking(true),
            _ => Ok(()),
        }
        .map_err(|error| error.to_string())?;
        return Ok(socket);
    }
    Err(last)
}

/// The next message, or `None` if none came for a moment.
fn next(socket: &mut Socket) -> Result<Option<Incoming>, Failure> {
    match socket.read() {
        Ok(Message::Text(text)) => Ok(Incoming::parse(&text)),
        Ok(Message::Close(frame)) => {
            let reason = frame.map(|frame| format!(" ({})", u16::from(frame.code))).unwrap_or_default();
            Err(Failure::Network(format!("Twitch cerró la conexión{reason}")))
        }
        // The answer to a ping goes out with the next reading.
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(error)) if error.kind() == ErrorKind::WouldBlock => {
            std::thread::sleep(TICK);
            Ok(None)
        }
        Err(error) => Err(Failure::Network(error.to_string())),
    }
}

// ---- What the events say ----

fn parse_event(kind: &str, event: &Value, at: i64) -> Option<Activity> {
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_string();
    let number = |name: &str| event[name].as_u64().unwrap_or_default();
    let tier = match event["tier"].as_str() {
        Some("3000") => 3,
        Some("2000") => 2,
        _ => 1,
    };
    let anonymous = event["is_anonymous"].as_bool().unwrap_or(false);
    let who = if anonymous { String::new() } else { name(event, "user") };
    let activity = |who: String, what: What| Some(Activity { at, who, what });
    match kind {
        "channel.follow" => {
            let at = event["followed_at"].as_str().and_then(seconds).unwrap_or(at);
            Some(Activity { at, who, what: What::Follow })
        }
        // A gifted one is already told by the gift, once for all of them.
        "channel.subscribe" if event["is_gift"].as_bool() == Some(true) => None,
        "channel.subscribe" => activity(who, What::Subscription { tier }),
        "channel.subscription.message" => {
            let message = text(&event["message"]["text"]);
            activity(who, What::Resubscription { tier, months: number("cumulative_months"), message })
        }
        "channel.subscription.gift" => activity(who, What::Gifts { tier, total: number("total") }),
        "channel.cheer" => activity(who, What::Bits { bits: number("bits"), message: text(&event["message"]) }),
        "channel.raid" => activity(name(event, "from_broadcaster_user"), What::Raid { viewers: number("viewers") }),
        "channel.channel_points_custom_reward_redemption.add" => {
            let what =
                What::Redemption { reward: text(&event["reward"]["title"]), message: text(&event["user_input"]) };
            activity(who, what)
        }
        _ => None,
    }
}

/// The name shown of `who`, or the one of the account if there is none.
fn name(event: &Value, who: &str) -> String {
    let field = |suffix: &str| event[format!("{who}_{suffix}")].as_str().filter(|name| !name.is_empty());
    field("name").or_else(|| field("login")).unwrap_or_default().to_string()
}

fn parse_followers(body: &Value) -> Vec<Activity> {
    let data = body["data"].as_array().into_iter().flatten();
    data.filter_map(|follower| {
        let at = seconds(follower["followed_at"].as_str()?)?;
        Some(Activity { at, who: name(follower, "user"), what: What::Follow })
    })
    .collect()
}

/// A time such as `2026-12-24T18:16:11.17Z` in seconds since 1970. Twitch
/// always gives them in universal time.
fn seconds(text: &str) -> Option<i64> {
    let number = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Years that begin in March, so that the odd day of February comes last.
    let year = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + day_of_year - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(kind: &str, event: Value) -> Option<(String, What)> {
        parse_event(kind, &event, 100).map(|activity| (activity.who, activity.what))
    }

    #[test]
    fn reads_each_kind_of_event() {
        let ana = || "Ana_VT".to_string();
        assert_eq!(
            told("channel.subscribe", json!({"user_name": "Ana_VT", "tier": "1000", "is_gift": false})),
            Some((ana(), What::Subscription { tier: 1 }))
        );
        assert_eq!(told("channel.subscribe", json!({"user_name": "Ana_VT", "tier": "1000", "is_gift": true})), None);
        assert_eq!(
            told(
                "channel.subscription.message",
                json!({"user_name": "Ana_VT", "tier": "3000", "cumulative_months": 15, "message": {"text": " ¡Hola! "}})
            ),
            Some((ana(), What::Resubscription { tier: 3, months: 15, message: "¡Hola!".into() }))
        );
        assert_eq!(
            told(
                "channel.subscription.gift",
                json!({"user_name": null, "tier": "2000", "total": 5, "is_anonymous": true})
            ),
            Some((String::new(), What::Gifts { tier: 2, total: 5 }))
        );
        assert_eq!(
            told("channel.cheer", json!({"user_name": "Ana_VT", "is_anonymous": false, "bits": 300, "message": "va"})),
            Some((ana(), What::Bits { bits: 300, message: "va".into() }))
        );
        assert_eq!(
            told("channel.raid", json!({"from_broadcaster_user_name": "Ana_VT", "viewers": 42})),
            Some((ana(), What::Raid { viewers: 42 }))
        );
        assert_eq!(
            told(
                "channel.channel_points_custom_reward_redemption.add",
                json!({"user_name": "Ana_VT", "user_input": "", "reward": {"title": "Hidrátate", "cost": 100}})
            ),
            Some((ana(), What::Redemption { reward: "Hidrátate".into(), message: String::new() }))
        );
        assert_eq!(told("channel.otra_cosa", json!({})), None);
    }

    #[test]
    fn a_follow_has_its_own_time() {
        let event = json!({"user_name": "", "user_login": "ana", "followed_at": "1970-01-02T00:00:05.5Z"});
        let follow = parse_event("channel.follow", &event, 100).unwrap();
        assert_eq!((follow.at, follow.who.as_str()), (86_405, "ana"));
        let list = parse_followers(&json!({"data": [event, {"user_name": "sin fecha"}]}));
        assert_eq!(list, [follow]);
    }

    #[test]
    fn reads_times() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2000-02-29T12:00:00Z"), Some(951_825_600));
        assert_eq!(seconds("2026-12-24T18:16:11.17106713Z"), Some(1_798_136_171));
        assert_eq!(seconds("ayer"), None);
        assert_eq!(seconds(""), None);
    }

    #[test]
    fn only_goes_where_twitch_is() {
        assert!(trusted("wss://eventsub.wss.twitch.tv?x=1"));
        assert!(trusted("wss://cell-c.eventsub.wss.twitch.tv/ws?id=abc"));
        assert!(!trusted("wss://eventsub.wss.twitch.tv.example.com/ws"));
        assert!(!trusted("wss://example.com/.twitch.tv"));
        assert!(!trusted("ws://eventsub.wss.twitch.tv/ws"));
        assert!(!trusted("wss://user@example.com?.twitch.tv"));
    }

    #[test]
    fn a_repeated_message_counts_once() {
        let message =
            Incoming::parse(r#"{"metadata": {"message_id": "a", "message_type": "notification"}, "payload": {}}"#)
                .unwrap();
        let mut seen = VecDeque::new();
        assert!(!message.repeated(&mut seen));
        assert!(message.repeated(&mut seen));
    }

    #[test]
    fn a_connection_is_welcomed_and_then_listens() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            let welcome = r#"{"metadata": {"message_id": "1", "message_type": "session_welcome"},
                "payload": {"session": {"id": "abc", "keepalive_timeout_seconds": 30}}}"#;
            socket.send(Message::text(welcome)).unwrap();
            socket.send(Message::Ping(Vec::new().into())).unwrap();
            // The ping is answered, and only then something happens.
            assert!(socket.read().unwrap().is_pong());
            let raid = r#"{"metadata": {"message_id": "2", "message_type": "notification",
                "subscription_type": "channel.raid"}, "payload": {"event": {"viewers": 3}}}"#;
            socket.send(Message::text(raid)).unwrap();
            let _ = socket.close(None);
            while socket.read().is_ok() {}
        });
        let (mut socket, welcome) = open(&format!("ws://127.0.0.1:{port}/ws"), &|| true).unwrap();
        assert_eq!((welcome.id.as_str(), welcome.silence), ("abc", Duration::from_secs(40)));
        let until = Instant::now() + Duration::from_secs(5);
        let mut subject = None;
        let end = loop {
            assert!(Instant::now() < until);
            match next(&mut socket) {
                Ok(Some(message)) => subject = Some(message.subject),
                Ok(None) => {}
                Err(failure) => break failure,
            }
        };
        assert_eq!(subject.as_deref(), Some("channel.raid"));
        assert!(matches!(end, Failure::Network(_)));
        drop(socket);
        server.join().unwrap();
    }

    /// The part of TLS is set up right: against a server that is not one, the
    /// connection fails instead of stopping the thread.
    #[test]
    fn a_secure_connection_can_be_tried() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || drop(listener.accept()));
        assert!(connect(&format!("wss://127.0.0.1:{port}/ws")).is_err());
    }
}
