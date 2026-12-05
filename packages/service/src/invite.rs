use crate::invite_embed::{self, InviteDetails};
use crate::linked_roles::{DISCORD_API, USER_AGENT, send_json};
use serde::Deserialize;
use serde_json::json;
use worker::{Headers, Method, Request, Response, Result, RouteContext, Router, Url};

const INVITE_CHANNEL: &str = "1575508340916625595";
const INVITE_KEY: &str = "invite:astral";
const INVITE_MAX_AGE_SECONDS: u64 = 604_800;
const INVITE_CACHE_SECONDS: u64 = 86_400;
const INVITE_HOST: &str = "discord.";

#[derive(Deserialize)]
struct Invite {
    code: String,
}

pub fn invite_url(code: &str) -> String {
    format!("https://discord.gg/{code}")
}

fn bot_headers(context: &RouteContext<()>) -> Result<Headers> {
    let bot_token = context.secret("DISCORD_BOT_TOKEN")?.to_string();
    let headers = Headers::new();
    headers.set("Authorization", &format!("Bot {bot_token}"))?;
    headers.set("User-Agent", USER_AGENT)?;
    Ok(headers)
}

async fn create_invite(context: &RouteContext<()>) -> Result<String> {
    let headers = bot_headers(context)?;
    headers.set("Content-Type", "application/json")?;
    headers.set("X-Audit-Log-Reason", "astral.llc invite link")?;
    let body = json!({ "max_age": INVITE_MAX_AGE_SECONDS, "max_uses": 0, "unique": false });
    let invite: Invite = send_json(
        &format!("{DISCORD_API}/channels/{INVITE_CHANNEL}/invites"),
        Method::Post,
        headers,
        Some(body.to_string()),
    )
    .await?;
    Ok(invite.code)
}

async fn current_code(context: &RouteContext<()>) -> Result<String> {
    let store = context.kv("LINKS")?;
    if let Some(code) = store.get(INVITE_KEY).text().await? {
        return Ok(code);
    }
    let code = create_invite(context).await?;
    store
        .put(INVITE_KEY, &code)?
        .expiration_ttl(INVITE_CACHE_SECONDS)
        .execute()
        .await?;
    Ok(code)
}

async fn details(context: &RouteContext<()>, code: &str) -> Result<InviteDetails> {
    let headers = bot_headers(context)?;
    let mut details: InviteDetails = send_json(
        &format!("{DISCORD_API}/invites/{code}?with_counts=true"),
        Method::Get,
        headers.clone(),
        None,
    )
    .await?;
    match crate::invite_emojis::dots(context, &headers).await {
        Ok(dots) => details.dots = dots,
        Err(error) => worker::console_error!("Failed to prepare the invite emojis: {error}"),
    }
    Ok(details)
}

async fn embed(context: &RouteContext<()>, code: &str) -> Result<Response> {
    let details = details(context, code).await.unwrap_or_else(|error| {
        worker::console_error!("Failed to read the astral invite {code}: {error}");
        InviteDetails::default()
    });
    let headers = Headers::new();
    headers.set("Content-Type", "text/html; charset=utf-8")?;
    headers.set("Cache-Control", "public, max-age=300")?;
    Ok(Response::ok(invite_embed::page(&details, &invite_url(code)))?.with_headers(headers))
}

async fn redirect(request: Request, context: RouteContext<()>) -> Result<Response> {
    let crawler = request
        .headers()
        .get("User-Agent")?
        .is_some_and(|agent| invite_embed::is_crawler(&agent));
    match current_code(&context).await {
        Ok(code) if crawler => embed(&context, &code).await,
        Ok(code) => Response::redirect_with_status(Url::parse(&invite_url(&code))?, 302),
        Err(error) => {
            worker::console_error!("Failed to create the astral invite: {error}");
            Response::error("The Discord invite is unavailable right now", 503)
        }
    }
}

async fn root(request: Request, context: RouteContext<()>) -> Result<Response> {
    let host = request.url()?.host_str().unwrap_or_default().to_owned();
    if host.starts_with(INVITE_HOST) {
        return redirect(request, context).await;
    }
    Response::error("Not found", 404)
}

pub fn routes(router: Router<'_, ()>) -> Router<'_, ()> {
    router
        .get_async("/", root)
        .head_async("/", root)
        .get_async("/discord", redirect)
        .head_async("/discord", redirect)
}
