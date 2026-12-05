use serde::Deserialize;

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
const FALLBACK_DESCRIPTION: &str = "Native Phoenix client mod with Lua plugins";

#[derive(Deserialize, Default)]
pub struct Guild {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub description: Option<String>,
}

#[derive(Deserialize, Default)]
pub struct InviteDetails {
    pub guild: Option<Guild>,
    pub approximate_member_count: Option<u64>,
    pub approximate_presence_count: Option<u64>,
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
        (Some(online), Some(members)) => Some(format!("{online} Online · {members} Members")),
        (None, Some(members)) => Some(format!("{members} Members")),
        _ => None,
    }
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
        "<!DOCTYPE html>\n<html><head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<meta property=\"og:site_name\" content=\"Discord\">\n<meta property=\"og:type\" content=\"website\">\n<meta property=\"og:title\" content=\"{title}\">\n<meta property=\"og:description\" content=\"{description}\">\n<meta property=\"og:url\" content=\"{url}\">\n{image}<meta name=\"theme-color\" content=\"{THEME_COLOR}\">\n<meta http-equiv=\"refresh\" content=\"0; url={url}\">\n</head><body><a href=\"{url}\">{title}</a></body></html>\n",
        title = escape(&title),
        description = escape(&description),
        url = escape(invite_url),
    )
}
