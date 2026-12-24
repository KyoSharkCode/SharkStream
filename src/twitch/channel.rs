//! How the channel is presented on Twitch: the title, the category (the game)
//! and the tags.

use std::sync::Mutex;

use serde_json::{json, Value};

use super::{agent, helix_get, places, reply, signed, with_session, Failure, Tokens};
use crate::i18n::{tr, trf};

/// The limits of Twitch.
pub const TITLE_LIMIT: usize = 140;
pub const TAGS_LIMIT: usize = 10;
pub const TAG_LIMIT: usize = 25;

/// A game, or one of the other categories of Twitch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Category {
    /// Empty: no category.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Channel {
    pub title: String,
    pub category: Category,
    pub tags: Vec<String>,
}

fn text(value: &Value, name: &str) -> String {
    value.get(name).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn parse_channel(body: &Value) -> Option<Channel> {
    let data = body.get("data")?.get(0)?;
    let tags = data.get("tags").and_then(Value::as_array).into_iter().flatten();
    Some(Channel {
        title: text(data, "title"),
        category: Category { id: text(data, "game_id"), name: text(data, "game_name") },
        tags: tags.filter_map(Value::as_str).map(str::to_string).collect(),
    })
}

fn parse_categories(body: &Value) -> Vec<Category> {
    let data = body.get("data").and_then(Value::as_array).into_iter().flatten();
    data.map(|data| Category { id: text(data, "id"), name: text(data, "name") })
        .filter(|category| !category.id.is_empty() && !category.name.is_empty())
        .collect()
}

pub(super) fn load(tokens: &Mutex<Option<Tokens>>) -> Result<Channel, Failure> {
    let reply = helix_get(tokens, "channels", |user| vec![("broadcaster_id", user.to_string())])?;
    parse_channel(&reply.body).ok_or_else(|| Failure::Refused("respuesta sin canal".into()))
}

pub(super) fn search(tokens: &Mutex<Option<Tokens>>, query: &str) -> Result<Vec<Category>, Failure> {
    let reply =
        helix_get(tokens, "search/categories", |_| vec![("query", query.to_string()), ("first", "20".to_string())])?;
    let mut found = parse_categories(&reply.body);
    best_first(&mut found, query);
    Ok(found)
}

/// The one written exactly, then the ones that begin like that, then the rest
/// as Twitch gives them.
fn best_first(found: &mut [Category], query: &str) {
    let query = query.trim().to_lowercase();
    found.sort_by_key(|category| {
        let name = category.name.to_lowercase();
        if name == query {
            0
        } else if name.starts_with(&query) {
            1
        } else {
            2
        }
    });
}

pub(super) fn save(tokens: &Mutex<Option<Tokens>>, channel: &Channel) -> Result<(), Failure> {
    let body = body(channel);
    with_session(tokens, |current| {
        let request = agent().patch(format!("{}/channels", places().helix)).query("broadcaster_id", &current.user_id);
        reply(signed(request, current).content_type("application/json").send(body.to_string()))
    })
    .map(drop)
}

fn body(channel: &Channel) -> Value {
    // «0» takes the category away.
    let game = if channel.category.id.is_empty() { "0" } else { &channel.category.id };
    json!({ "title": channel.title, "game_id": game, "tags": channel.tags })
}

/// The tags written in a text, separated by commas or spaces. They cannot have
/// spaces or symbols; `Err` says what is wrong with them.
pub fn parse_tags(text: &str) -> Result<Vec<String>, String> {
    let mut tags: Vec<String> = Vec::new();
    let written = text.split(|c: char| c == ',' || c.is_whitespace());
    for tag in written.map(|tag| tag.trim_start_matches('#')).filter(|tag| !tag.is_empty()) {
        if !tag.chars().all(char::is_alphanumeric) {
            return Err(trf(
                "«{}» no vale: las etiquetas solo llevan letras y números.",
                "“{}” is not valid: tags only have letters and numbers.",
                &[tag],
            ));
        }
        if tag.chars().count() > TAG_LIMIT {
            return Err(trf(
                "«{}» es muy larga: caben {} letras.",
                "“{}” is too long: up to {} letters.",
                &[tag, &TAG_LIMIT.to_string()],
            ));
        }
        if !tags.iter().any(|known| known.to_lowercase() == tag.to_lowercase()) {
            tags.push(tag.to_string());
        }
    }
    if tags.len() > TAGS_LIMIT {
        return Err(tr("Twitch admite 10 etiquetas como mucho.", "Twitch allows 10 tags at most.").to_string());
    }
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_channel() {
        let body = json!({"data": [{
            "broadcaster_id": "1", "broadcaster_language": "es", "game_id": "509658", "game_name": "Just Chatting",
            "title": "¡Hola!", "delay": 0, "tags": ["VTuber", "Español"]
        }]});
        let channel = parse_channel(&body).unwrap();
        assert_eq!(channel.title, "¡Hola!");
        assert_eq!(channel.category, Category { id: "509658".into(), name: "Just Chatting".into() });
        assert_eq!(channel.tags, ["VTuber", "Español"]);
        assert_eq!(parse_channel(&json!({"data": []})), None);
        // A channel that was never set up.
        let bare = parse_channel(&json!({"data": [{"title": "", "game_id": "", "game_name": "", "tags": null}]}));
        assert_eq!(bare, Some(Channel::default()));
    }

    #[test]
    fn finds_the_category_written() {
        let body = json!({"data": [
            {"id": "1", "name": "Portal 2"}, {"id": "2", "name": "The Portal"}, {"id": "3", "name": "Portal"}, {"id": "4"}
        ]});
        let mut found = parse_categories(&body);
        assert_eq!(found.len(), 3);
        best_first(&mut found, "portal ");
        assert_eq!(found.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["3", "1", "2"]);
    }

    #[test]
    fn the_change_has_what_twitch_wants() {
        let mut channel = Channel { title: "Hola".into(), ..Default::default() };
        assert_eq!(body(&channel), json!({"title": "Hola", "game_id": "0", "tags": []}));
        channel.category.id = "33".into();
        channel.tags = vec!["VTuber".into()];
        assert_eq!(body(&channel), json!({"title": "Hola", "game_id": "33", "tags": ["VTuber"]}));
    }

    #[test]
    fn reads_the_tags_as_they_are_written() {
        assert_eq!(parse_tags("VTuber, Español  #anime,vtuber,").unwrap(), ["VTuber", "Español", "anime"]);
        assert_eq!(parse_tags("  ").unwrap(), Vec::<String>::new());
        assert!(parse_tags("just-chatting").is_err());
        assert!(parse_tags(&"a".repeat(26)).is_err());
        assert!(parse_tags(&"a".repeat(25)).is_ok());
        assert!(parse_tags("a b c d e f g h i j k").is_err());
    }
}
