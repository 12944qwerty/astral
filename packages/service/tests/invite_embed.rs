use astral_service::invite_embed::{
    Dots, Guild, InviteDetails, component_embed, escape_markdown, is_crawler, page,
};

const PAYLOAD_LIMIT: usize = 3_000;
const COMPONENT_LIMIT: usize = 40;

fn astral() -> InviteDetails {
    InviteDetails {
        guild: Some(Guild {
            id: "1".into(),
            name: "astral <beta>".into(),
            icon: Some("abc".into()),
            description: None,
        }),
        approximate_member_count: Some(34),
        approximate_presence_count: Some(13),
        dots: Dots::default(),
    }
}

#[test]
fn discord_and_other_link_crawlers_are_recognised() {
    assert!(is_crawler(
        "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)"
    ));
    assert!(is_crawler("TelegramBot (like TwitterBot)"));
    assert!(!is_crawler(
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)"
    ));
}

#[test]
fn the_page_describes_the_server_and_links_the_invite() {
    let html = page(&astral(), "https://discord.gg/code");
    assert!(
        html.contains(
            "<meta property=\"og:title\" content=\"Join astral &lt;beta&gt; on Discord\">"
        )
    );
    assert!(html.contains("13 Online"));
    assert!(html.contains("<script id=\"discord:component-embed\" type=\"application/json\">"));
    assert!(!html.contains("http-equiv"));
    assert!(html.contains("https://cdn.discordapp.com/icons/1/abc.png?size=256"));
    assert!(html.contains("<meta property=\"og:url\" content=\"https://discord.gg/code\">"));
}

#[test]
fn a_missing_invite_still_gives_a_usable_page() {
    let html = page(&InviteDetails::default(), "https://discord.gg/code");
    assert!(html.contains("Join astral on Discord"));
    assert!(!html.contains("og:image"));
}

fn count_components(value: &serde_json::Value) -> usize {
    let own = usize::from(value.get("type").is_some());
    let children: usize = value
        .get("components")
        .and_then(serde_json::Value::as_array)
        .map_or(0, |children| children.iter().map(count_components).sum());
    let accessory = value.get("accessory").map_or(0, count_components);
    own + children + accessory
}

#[test]
fn the_component_embed_is_one_container_with_a_join_link() {
    let embed = component_embed(&astral(), "https://discord.gg/code");
    let container = &embed["component"];
    assert_eq!(container["type"], 17);
    assert_eq!(
        container["components"][0]["accessory"]["media"]["url"],
        "https://cdn.discordapp.com/icons/1/abc.png?size=256"
    );
    let row = container["components"]
        .as_array()
        .and_then(|components| components.last())
        .cloned()
        .unwrap_or_default();
    assert_eq!(row["components"][0]["style"], 5);
    assert_eq!(row["components"][0]["url"], "https://discord.gg/code");
    assert!(embed.to_string().len() < PAYLOAD_LIMIT);
    assert!(count_components(container) <= COMPONENT_LIMIT);
}

#[test]
fn script_markup_cannot_end_the_script_early() {
    let mut details = astral();
    if let Some(guild) = details.guild.as_mut() {
        guild.description = Some("</script><b>".into());
    }
    let html = page(&details, "https://discord.gg/code");
    assert_eq!(html.matches("</script>").count(), 1);
}

#[test]
fn server_text_is_markdown_escaped_and_bold() {
    assert_eq!(escape_markdown("a*b_c#"), "a\\*b\\_c\\#");
    let embed = component_embed(&astral(), "https://discord.gg/code");
    let section = &embed["component"]["components"][0]["components"];
    assert_eq!(
        section[0]["content"],
        "-# You've been invited to join a server"
    );
    assert_eq!(section[1]["content"], "**astral \\<beta\\>**");
}

#[test]
fn custom_dots_replace_the_unicode_circles() {
    let mut details = astral();
    details.dots = Dots {
        online: "<:astral_online:1>".into(),
        members: "<:astral_members:2>".into(),
    };
    let embed = component_embed(&details, "https://discord.gg/code");
    assert_eq!(
        embed["component"]["components"][0]["components"][2]["content"],
        "<:astral_online:1> 13 Online · <:astral_members:2> 34 Members"
    );
}
