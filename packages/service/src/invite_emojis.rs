use serde::{Deserialize, Serialize};
use serde_json::json;
use worker::{Headers, Method, Result, RouteContext};

use crate::invite_embed::Dots;
use crate::linked_roles::{DISCORD_API, send_json};

const EMOJI_KEY: &str = "invite:emojis";
const EMOJI_CACHE_SECONDS: u64 = 86_400;
const ONLINE: &str = "astral_online";
const MEMBERS: &str = "astral_members";
const ONLINE_IMAGE: &[u8] = include_bytes!("../assets/online.png");
const MEMBERS_IMAGE: &[u8] = include_bytes!("../assets/members.png");
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(Deserialize, Serialize, Clone)]
struct Emoji {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct EmojiList {
    items: Vec<Emoji>,
}

pub fn base64(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, byte)| {
            word | u32::from(*byte) << (16 - 8 * index)
        });
        for position in 0..4 {
            if position > chunk.len() {
                encoded.push('=');
            } else {
                encoded.push(char::from(
                    BASE64[(word >> (18 - 6 * position) & 0x3F) as usize],
                ));
            }
        }
    }
    encoded
}

pub fn markup(name: &str, id: &str) -> String {
    format!("<:{name}:{id}>")
}

async fn listed(headers: &Headers, application: &str) -> Result<Vec<Emoji>> {
    let list: EmojiList = send_json(
        &format!("{DISCORD_API}/applications/{application}/emojis"),
        Method::Get,
        headers.clone(),
        None,
    )
    .await?;
    Ok(list.items)
}

async fn uploaded(headers: &Headers, application: &str, name: &str, image: &[u8]) -> Result<Emoji> {
    let body = json!({ "name": name, "image": format!("data:image/png;base64,{}", base64(image)) });
    let headers = headers.clone();
    headers.set("Content-Type", "application/json")?;
    send_json(
        &format!("{DISCORD_API}/applications/{application}/emojis"),
        Method::Post,
        headers,
        Some(body.to_string()),
    )
    .await
}

async fn ensure(headers: &Headers, application: &str) -> Result<Dots> {
    let existing = listed(headers, application).await?;
    let found = |name: &str| existing.iter().find(|emoji| emoji.name == name).cloned();
    let online = match found(ONLINE) {
        Some(emoji) => emoji,
        None => uploaded(headers, application, ONLINE, ONLINE_IMAGE).await?,
    };
    let members = match found(MEMBERS) {
        Some(emoji) => emoji,
        None => uploaded(headers, application, MEMBERS, MEMBERS_IMAGE).await?,
    };
    Ok(Dots {
        online: markup(&online.name, &online.id),
        members: markup(&members.name, &members.id),
    })
}

pub async fn dots(context: &RouteContext<()>, headers: &Headers) -> Result<Dots> {
    let store = context.kv("LINKS")?;
    if let Some(cached) = store.get(EMOJI_KEY).json::<Dots>().await? {
        return Ok(cached);
    }
    let application = context.secret("DISCORD_CLIENT_ID")?.to_string();
    let dots = ensure(headers, &application).await?;
    store
        .put(EMOJI_KEY, &dots)?
        .expiration_ttl(EMOJI_CACHE_SECONDS)
        .execute()
        .await?;
    Ok(dots)
}
