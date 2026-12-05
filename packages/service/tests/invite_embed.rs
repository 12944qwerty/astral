use astral_service::invite_embed::{Guild, InviteDetails, is_crawler, page};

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
fn the_page_describes_the_server_and_redirects_to_the_invite() {
    let html = page(&astral(), "https://discord.gg/code");
    assert!(
        html.contains(
            "<meta property=\"og:title\" content=\"Join astral &lt;beta&gt; on Discord\">"
        )
    );
    assert!(html.contains("13 Online · 34 Members"));
    assert!(html.contains("https://cdn.discordapp.com/icons/1/abc.png?size=256"));
    assert!(
        html.contains("<meta http-equiv=\"refresh\" content=\"0; url=https://discord.gg/code\">")
    );
}

#[test]
fn a_missing_invite_still_gives_a_usable_page() {
    let html = page(&InviteDetails::default(), "https://discord.gg/code");
    assert!(html.contains("Join astral on Discord"));
    assert!(!html.contains("og:image"));
}
