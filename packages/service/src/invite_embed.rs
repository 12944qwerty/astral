use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const CRAWLERS: [&str; 6] = [
    "discordbot",
    "twitterbot",
    "slackbot",
    "telegrambot",
    "facebookexternalhit",
    "whatsapp",
];
const ICON_SIZE: u32 = 256;
const THEME_COLOR: &str = "#5865F2";
const ACCENT_COLOR: u32 = 0x58_65_F2;
const CONTAINER: u8 = 17;
const SECTION: u8 = 9;
const TEXT_DISPLAY: u8 = 10;
const THUMBNAIL: u8 = 11;
const SEPARATOR: u8 = 14;
const SMALL_SPACING: u8 = 1;
const MARKDOWN_SPECIALS: &str = "\\`*_{}[]()<>#+-.!|~";
const ACTION_ROW: u8 = 1;
const BUTTON: u8 = 2;
const LINK_STYLE: u8 = 5;
const FALLBACK_DESCRIPTION: &str = "Native Phoenix client mod with Lua plugins";

#[derive(Deserialize, Default)]
pub struct Guild {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub description: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
pub struct Dots {
    pub online: String,
    pub members: String,
}

impl Default for Dots {
    fn default() -> Self {
        Self {
            online: "🟢".into(),
            members: "⚪".into(),
        }
    }
}

#[derive(Deserialize, Default)]
pub struct InviteDetails {
    pub guild: Option<Guild>,
    pub approximate_member_count: Option<u64>,
    pub approximate_presence_count: Option<u64>,
    #[serde(skip)]
    pub dots: Dots,
}

pub fn is_crawler(user_agent: &str) -> bool {
    let lowered = user_agent.to_ascii_lowercase();
    CRAWLERS.iter().any(|crawler| lowered.contains(crawler))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn icon_url(guild: &Guild) -> Option<String> {
    guild.icon.as_ref().map(|icon| {
        format!(
            "https://cdn.discordapp.com/icons/{}/{icon}.png?size={ICON_SIZE}",
            guild.id
        )
    })
}

fn counts(details: &InviteDetails) -> Option<String> {
    match (
        details.approximate_presence_count,
        details.approximate_member_count,
    ) {
        (Some(online), Some(members)) => Some(format!(
            "{} {online} Online · {} {members} Members",
            details.dots.online, details.dots.members
        )),
        (None, Some(members)) => Some(format!("{} {members} Members", details.dots.members)),
        _ => None,
    }
}

pub fn escape_markdown(text: &str) -> String {
    text.chars()
        .flat_map(|character| {
            let escaped = MARKDOWN_SPECIALS.contains(character).then_some('\\');
            escaped.into_iter().chain(std::iter::once(character))
        })
        .collect()
}

fn text(content: String) -> Value {
    json!({ "type": TEXT_DISPLAY, "content": content })
}

pub fn component_embed(details: &InviteDetails, invite_url: &str) -> Value {
    let fallback = Guild::default();
    let guild = details.guild.as_ref().unwrap_or(&fallback);
    let name = if guild.name.is_empty() {
        "astral"
    } else {
        &guild.name
    };
    let mut texts = vec![
        text("-# You've been invited to join a server".to_owned()),
        text(format!("**{}**", escape_markdown(name))),
    ];
    texts.extend(counts(details).map(text));
    let header = match icon_url(guild) {
        Some(icon) => json!({
            "type": SECTION,
            "components": texts,
            "accessory": { "type": THUMBNAIL, "media": { "url": icon } },
        }),
        None => json!({ "type": SECTION, "components": texts }),
    };
    let mut components = vec![header];
    if let Some(description) = guild
        .description
        .clone()
        .filter(|description| !description.is_empty())
    {
        components.push(text(escape_markdown(&description)));
    }
    components.push(json!({ "type": SEPARATOR, "spacing": SMALL_SPACING }));
    components.push(json!({
        "type": ACTION_ROW,
        "components": [{ "type": BUTTON, "style": LINK_STYLE, "label": "Join", "url": invite_url }],
    }));
    json!({ "component": { "type": CONTAINER, "accent_color": ACCENT_COLOR, "components": components } })
}

fn script_json(value: &Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

pub fn page(details: &InviteDetails, invite_url: &str) -> String {
    let fallback = Guild::default();
    let guild = details.guild.as_ref().unwrap_or(&fallback);
    let name = if guild.name.is_empty() {
        "astral"
    } else {
        &guild.name
    };
    let title = format!("Join {name} on Discord");
    let mut lines: Vec<String> = Vec::new();
    lines.push(
        guild
            .description
            .clone()
            .filter(|description| !description.is_empty())
            .unwrap_or_else(|| FALLBACK_DESCRIPTION.to_owned()),
    );
    lines.extend(counts(details));
    let description = lines.join("\n");
    let image = icon_url(guild)
        .map(|url| {
            format!(
                "<meta property=\"og:image\" content=\"{}\">\n",
                escape(&url)
            )
        })
        .unwrap_or_default();
    format!(
        "<!DOCTYPE html>\n<html><head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<meta property=\"og:site_name\" content=\"Discord\">\n<meta property=\"og:type\" content=\"website\">\n<meta property=\"og:title\" content=\"{title}\">\n<meta property=\"og:description\" content=\"{description}\">\n<meta property=\"og:url\" content=\"{url}\">\n{image}<meta name=\"theme-color\" content=\"{THEME_COLOR}\">\n<meta name=\"twitter:card\" content=\"summary\">\n<script id=\"discord:component-embed\" type=\"application/json\">{embed}</script>\n</head><body><a href=\"{url}\">{title}</a></body></html>\n",
        title = escape(&title),
        description = escape(&description),
        url = escape(invite_url),
        embed = script_json(&component_embed(details, invite_url)),
    )
}
