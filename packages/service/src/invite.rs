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

async fn create_invite(context: &RouteContext<()>) -> Result<String> {
    let bot_token = context.secret("DISCORD_BOT_TOKEN")?.to_string();
    let headers = Headers::new();
    headers.set("Authorization", &format!("Bot {bot_token}"))?;
    headers.set("Content-Type", "application/json")?;
    headers.set("User-Agent", USER_AGENT)?;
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

async fn redirect(_request: Request, context: RouteContext<()>) -> Result<Response> {
    match current_code(&context).await {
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
    router.get_async("/", root).get_async("/discord", redirect)
}
