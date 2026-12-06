use crate::roles::{Contribution, Standing};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use worker::{
    Env, Fetch, Headers, Method, Request, RequestInit, Response, Result, RouteContext, Router, Url,
    kv::KvStore,
};

pub(crate) const DISCORD_API: &str = "https://discord.com/api/v10";
const GITHUB_API: &str = "https://api.github.com";
const REPOSITORY: &str = "astral-app/astral";
pub(crate) const USER_AGENT: &str = "astral-api";
const STATE_COOKIE: &str = "astral_oauth_state";
const STATE_TTL_SECONDS: u64 = 600;
const TOKEN_REFRESH_MARGIN_MS: f64 = 3_600_000.0;
const REFRESH_BATCH: u64 = 8;
const MAX_PULL_REQUEST_PAGES: usize = 4;
const BOOLEAN_EQUAL: u8 = 7;
const INTEGER_AT_LEAST: u8 = 2;

#[derive(Serialize, Deserialize)]
struct DiscordTokens {
    access_token: String,
    refresh_token: String,
    expires_at: f64,
}

#[derive(Serialize, Deserialize)]
struct PendingLink {
    discord_id: String,
    discord: DiscordTokens,
}

#[derive(Serialize, Deserialize)]
struct Link {
    discord_id: String,
    github_login: String,
    github_token: String,
    discord: DiscordTokens,
}

#[derive(Deserialize)]
struct DiscordTokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: f64,
}

#[derive(Deserialize)]
struct GitHubTokenResponse {
    access_token: Option<String>,
}

#[derive(Deserialize)]
struct DiscordUser {
    id: Option<String>,
}

#[derive(Deserialize)]
struct GitHubUser {
    login: Option<String>,
}

fn random_state() -> String {
    let mut bytes = [0u8; 24];
    getrandom::getrandom(&mut bytes).expect("the runtime provides randomness");
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn now_ms() -> f64 {
    worker::Date::now().as_millis() as f64
}

fn origin(request: &Request) -> Result<String> {
    let url = request.url()?;
    Ok(url.origin().ascii_serialization())
}

fn query(request: &Request, name: &str) -> Result<Option<String>> {
    Ok(request
        .url()?
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned()))
}

fn cookie_state(request: &Request) -> Result<Option<String>> {
    let cookies = request.headers().get("cookie")?.unwrap_or_default();
    Ok(cookies
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == STATE_COOKIE)
        .map(|(_, value)| value.to_owned()))
}

fn redirect_with_state(location: Url, state: &str) -> Result<Response> {
    let headers = Headers::new();
    headers.set("location", location.as_str())?;
    headers.set(
        "set-cookie",
        &format!(
            "{STATE_COOKIE}={state}; Max-Age={STATE_TTL_SECONDS}; Path=/; HttpOnly; Secure; SameSite=Lax"
        ),
    )?;
    Ok(Response::empty()?.with_status(302).with_headers(headers))
}

fn page(title: &str, body: &str, status: u16) -> Result<Response> {
    let html = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title><style>body{{font-family:system-ui;background:#111214;color:#f2f3f5;display:grid;place-items:center;min-height:90vh;margin:0}}main{{max-width:28rem;padding:2rem;text-align:center}}</style></head><body><main><h1>{title}</h1><p>{body}</p></main></body></html>"
    );
    Ok(Response::from_html(html)?.with_status(status))
}

fn failure(body: &str) -> Result<Response> {
    page("Linking failed", body, 400)
}

pub(crate) async fn send_json<T: DeserializeOwned>(
    url: &str,
    method: Method,
    headers: Headers,
    body: Option<String>,
) -> Result<T> {
    let mut init = RequestInit::new();
    init.with_method(method).with_headers(headers);
    if let Some(body) = body {
        init.with_body(Some(body.into()));
    }
    let mut response = Fetch::Request(Request::new_with_init(url, &init)?)
        .send()
        .await?;
    if !(200..300).contains(&response.status_code()) {
        let detail = response.text().await.unwrap_or_default();
        return Err(format!("{url} answered {}: {detail}", response.status_code()).into());
    }
    response.json().await
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut serializer = Url::parse("https://form.invalid").expect("static url");
    serializer.query_pairs_mut().extend_pairs(pairs);
    serializer.query().unwrap_or_default().to_owned()
}

fn form_headers() -> Result<Headers> {
    let headers = Headers::new();
    headers.set("content-type", "application/x-www-form-urlencoded")?;
    headers.set("accept", "application/json")?;
    headers.set("user-agent", USER_AGENT)?;
    Ok(headers)
}

pub(crate) fn bearer(token: &str, scheme: &str) -> Result<Headers> {
    let headers = Headers::new();
    headers.set("authorization", &format!("{scheme} {token}"))?;
    headers.set("content-type", "application/json")?;
    headers.set("accept", "application/json")?;
    headers.set("user-agent", USER_AGENT)?;
    Ok(headers)
}

fn tokens_from(response: DiscordTokenResponse) -> DiscordTokens {
    DiscordTokens {
        access_token: response.access_token,
        refresh_token: response.refresh_token,
        expires_at: now_ms() + response.expires_in * 1000.0,
    }
}

async fn discord_token(env: &Env, grant: &[(&str, &str)]) -> Result<DiscordTokens> {
    let client_id = env.secret("DISCORD_CLIENT_ID")?.to_string();
    let client_secret = env.secret("DISCORD_CLIENT_SECRET")?.to_string();
    let mut pairs = vec![
        ("client_id", client_id.as_str()),
        ("client_secret", client_secret.as_str()),
    ];
    pairs.extend_from_slice(grant);
    let response: DiscordTokenResponse = send_json(
        &format!("{DISCORD_API}/oauth2/token"),
        Method::Post,
        form_headers()?,
        Some(form(&pairs)),
    )
    .await?;
    Ok(tokens_from(response))
}

async fn fresh_discord_tokens(env: &Env, tokens: DiscordTokens) -> Result<DiscordTokens> {
    if tokens.expires_at - now_ms() > TOKEN_REFRESH_MARGIN_MS {
        return Ok(tokens);
    }
    discord_token(
        env,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &tokens.refresh_token),
        ],
    )
    .await
}

async fn github_token(env: &Env, code: &str, redirect_uri: &str) -> Result<String> {
    let client_id = env.secret("GITHUB_CLIENT_ID")?.to_string();
    let client_secret = env.secret("GITHUB_CLIENT_SECRET")?.to_string();
    let response: GitHubTokenResponse = send_json(
        "https://github.com/login/oauth/access_token",
        Method::Post,
        form_headers()?,
        Some(form(&[
            ("client_id", &client_id),
            ("client_secret", &client_secret),
            ("code", code),
            ("redirect_uri", redirect_uri),
        ])),
    )
    .await?;
    response
        .access_token
        .ok_or_else(|| "GitHub returned no access token".into())
}

fn pull_request_paths(page: &Value) -> impl Iterator<Item = &str> {
    page.pointer("/data/search/nodes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|node| node.pointer("/files/nodes").and_then(Value::as_array))
        .flatten()
        .filter_map(|file| file.get("path").and_then(Value::as_str))
}

async fn contribution(github_token: &str, login: &str) -> Result<Contribution> {
    let search = format!("repo:{REPOSITORY} is:pr is:merged author:{login}");
    let mut found = Contribution::None;
    let mut after = Value::Null;
    for _ in 0..MAX_PULL_REQUEST_PAGES {
        let body = json!({
            "query": "query($search:String!,$after:String){search(query:$search,type:ISSUE,first:25,after:$after){pageInfo{hasNextPage endCursor}nodes{...on PullRequest{files(first:100){nodes{path}}}}}}",
            "variables": { "search": search, "after": after },
        });
        let page: Value = send_json(
            &format!("{GITHUB_API}/graphql"),
            Method::Post,
            bearer(github_token, "Bearer")?,
            Some(body.to_string()),
        )
        .await?;
        found = pull_request_paths(&page).fold(found, Contribution::with_path);
        let info = page.pointer("/data/search/pageInfo");
        let more = info
            .and_then(|info| info.get("hasNextPage"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if found.contributor() || !more {
            break;
        }
        after = info
            .and_then(|info| info.get("endCursor"))
            .cloned()
            .unwrap_or(Value::Null);
    }
    Ok(found)
}

async fn sponsoring(github_token: &str) -> Result<bool> {
    let body = crate::sponsorship::query(&crate::sponsorship::sponsored_accounts());
    let answer: Value = send_json(
        &format!("{GITHUB_API}/graphql"),
        Method::Post,
        bearer(github_token, "Bearer")?,
        Some(body.to_string()),
    )
    .await?;
    Ok(crate::sponsorship::sponsors_any(&answer))
}

#[derive(Deserialize)]
struct SearchCount {
    total_count: u64,
}

async fn solved_issues(github_token: &str, login: &str) -> Result<u64> {
    let mut url = Url::parse(&format!("{GITHUB_API}/search/issues"))?;
    url.query_pairs_mut()
        .append_pair("q", &crate::support::issue_search(login, REPOSITORY))
        .append_pair("per_page", "1");
    let found: SearchCount = send_json(
        url.as_str(),
        Method::Get,
        bearer(github_token, "Bearer")?,
        None,
    )
    .await?;
    Ok(found.total_count)
}

async fn standing(github_token: &str, login: &str, helped_threads: usize) -> Result<Standing> {
    let contribution = contribution(github_token, login).await?;
    let issues = solved_issues(github_token, login)
        .await
        .unwrap_or_else(|error| {
            console_error(&format!(
                "Failed to count the solved issues of {login}: {error}"
            ));
            0
        });
    let sponsor = sponsoring(github_token).await.unwrap_or_else(|error| {
        console_error(&format!(
            "Failed to read the sponsorship of {login}: {error}"
        ));
        false
    });
    Ok(Standing {
        contribution,
        sponsor,
        answers: crate::support::answers(helped_threads, issues),
    })
}

async fn push_role_connection(
    env: &Env,
    tokens: &DiscordTokens,
    login: &str,
    found: Standing,
) -> Result<()> {
    let client_id = env.secret("DISCORD_CLIENT_ID")?.to_string();
    let body = json!({
        "platform_name": "GitHub",
        "platform_username": login,
        "metadata": {
            "addon_developer": u8::from(found.contribution.addon_developer()),
            "contributor": u8::from(found.contribution.contributor()),
            "sponsor": u8::from(found.sponsor),
            "answers": found.answers,
        },
    });
    let _: Value = send_json(
        &format!("{DISCORD_API}/users/@me/applications/{client_id}/role-connection"),
        Method::Put,
        bearer(&tokens.access_token, "Bearer")?,
        Some(body.to_string()),
    )
    .await?;
    Ok(())
}

async fn take_state<T: DeserializeOwned>(
    request: &Request,
    store: &KvStore,
    prefix: &str,
) -> Result<Option<T>> {
    let (Some(state), Some(cookie)) = (query(request, "state")?, cookie_state(request)?) else {
        return Ok(None);
    };
    if state != cookie {
        return Ok(None);
    }
    let key = format!("{prefix}:{state}");
    let stored = store.get(&key).json::<T>().await?;
    store.delete(&key).await?;
    Ok(stored)
}

async fn put_state(store: &KvStore, key: &str, value: String) -> Result<()> {
    store
        .put(key, value)?
        .expiration_ttl(STATE_TTL_SECONDS)
        .execute()
        .await?;
    Ok(())
}

async fn start(request: Request, context: RouteContext<()>) -> Result<Response> {
    let store = context.kv("LINKS")?;
    let state = random_state();
    put_state(&store, &format!("discord:{state}"), "1".into()).await?;
    let mut location = Url::parse("https://discord.com/oauth2/authorize")?;
    location.query_pairs_mut().extend_pairs([
        (
            "client_id",
            context.secret("DISCORD_CLIENT_ID")?.to_string().as_str(),
        ),
        (
            "redirect_uri",
            &format!("{}/discord/callback", origin(&request)?),
        ),
        ("response_type", "code"),
        ("scope", "role_connections.write identify"),
        ("prompt", "consent"),
        ("state", &state),
    ]);
    redirect_with_state(location, &state)
}

async fn discord_callback(request: Request, context: RouteContext<()>) -> Result<Response> {
    let store = context.kv("LINKS")?;
    let Some(code) = query(&request, "code")? else {
        return failure("Discord did not approve the link.");
    };
    if take_state::<Value>(&request, &store, "discord")
        .await?
        .is_none()
    {
        return failure("This link expired. Start again from Discord.");
    }
    let redirect_uri = format!("{}/discord/callback", origin(&request)?);
    let discord = match discord_token(
        &context.env,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect_uri),
        ],
    )
    .await
    {
        Ok(tokens) => tokens,
        Err(error) => {
            console_error(&format!("Failed to exchange the Discord code: {error}"));
            return failure("Discord did not accept the sign-in. Start again from Discord.");
        }
    };
    let user: DiscordUser = send_json(
        &format!("{DISCORD_API}/users/@me"),
        Method::Get,
        bearer(&discord.access_token, "Bearer")?,
        None,
    )
    .await?;
    let Some(discord_id) = user.id else {
        return failure("Discord did not say who you are.");
    };
    let state = random_state();
    let pending = PendingLink {
        discord_id,
        discord,
    };
    put_state(
        &store,
        &format!("github:{state}"),
        serde_json::to_string(&pending)?,
    )
    .await?;
    let mut location = Url::parse("https://github.com/login/oauth/authorize")?;
    location.query_pairs_mut().extend_pairs([
        (
            "client_id",
            context.secret("GITHUB_CLIENT_ID")?.to_string().as_str(),
        ),
        (
            "redirect_uri",
            &format!("{}/github/callback", origin(&request)?),
        ),
        ("allow_signup", "false"),
        ("state", &state),
    ]);
    redirect_with_state(location, &state)
}

fn granted(found: Standing) -> String {
    let contribution = match found.contribution {
        Contribution::Outside => "You qualify for the Contributor role.",
        Contribution::AddonsOnly => "You qualify for the Addon Developer role.",
        Contribution::None => {
            "No merged pull request of yours was found yet. Your roles update by themselves once one merges."
        }
    };
    let sponsor = if found.sponsor {
        " You also qualify for the Sponsor role. Thank you!"
    } else {
        ""
    };
    let answers = match found.answers {
        0 => String::new(),
        1 => " You helped solve 1 support question.".to_owned(),
        count => format!(" You helped solve {count} support questions."),
    };
    format!("{contribution}{sponsor}{answers}")
}

async fn github_callback(request: Request, context: RouteContext<()>) -> Result<Response> {
    let store = context.kv("LINKS")?;
    let Some(code) = query(&request, "code")? else {
        return failure("GitHub did not approve the link.");
    };
    let Some(pending) = take_state::<PendingLink>(&request, &store, "github").await? else {
        return failure("This link expired. Start again from Discord.");
    };
    let redirect_uri = format!("{}/github/callback", origin(&request)?);
    let linked = link_github(&context.env, &store, pending, &code, &redirect_uri).await;
    match linked {
        Ok((login, found)) => page(&format!("Linked as {login}"), &granted(found), 200),
        Err(error) => {
            console_error(&format!("Failed to link GitHub: {error}"));
            failure("GitHub or Discord refused the link. Start again from Discord.")
        }
    }
}

async fn link_github(
    env: &Env,
    store: &KvStore,
    pending: PendingLink,
    code: &str,
    redirect_uri: &str,
) -> Result<(String, Standing)> {
    let github_token = github_token(env, code, redirect_uri).await?;
    let user: GitHubUser = send_json(
        &format!("{GITHUB_API}/user"),
        Method::Get,
        bearer(&github_token, "Bearer")?,
        None,
    )
    .await?;
    let login = user.login.ok_or("GitHub did not say who you are")?;
    let helped = crate::support_scan::helped_threads(store, &pending.discord_id).await;
    let found = standing(&github_token, &login, helped).await?;
    if let Err(error) = register_metadata(env).await {
        console_error(&format!("Failed to register linked role metadata: {error}"));
    }
    push_role_connection(env, &pending.discord, &login, found).await?;
    crate::badges::remember(store, &pending.discord_id, found).await?;
    let link = Link {
        discord_id: pending.discord_id,
        github_login: login.clone(),
        github_token,
        discord: pending.discord,
    };
    store
        .put(
            &format!("link:{}", link.discord_id),
            serde_json::to_string(&link)?,
        )?
        .execute()
        .await?;
    Ok((login, found))
}

async fn register_metadata(env: &Env) -> Result<()> {
    let client_id = env.secret("DISCORD_CLIENT_ID")?.to_string();
    let bot_token = env.secret("DISCORD_BOT_TOKEN")?.to_string();
    let body = json!([
        {
            "key": "addon_developer",
            "name": "Addon developer",
            "description": "Has merged addons into astral",
            "type": BOOLEAN_EQUAL,
        },
        {
            "key": "contributor",
            "name": "Contributor",
            "description": "Has merged changes to astral itself",
            "type": BOOLEAN_EQUAL,
        },
        {
            "key": "sponsor",
            "name": "Sponsor",
            "description": "Sponsors astral or its maintainers on GitHub Sponsors",
            "type": BOOLEAN_EQUAL,
        },
        {
            "key": "answers",
            "name": "Support answers",
            "description": "Support threads and GitHub issues they helped solve",
            "type": INTEGER_AT_LEAST,
        },
    ]);
    let _: Value = send_json(
        &format!("{DISCORD_API}/applications/{client_id}/role-connections/metadata"),
        Method::Put,
        bearer(&bot_token, "Bot")?,
        Some(body.to_string()),
    )
    .await?;
    Ok(())
}

async fn refresh_link(env: &Env, store: &KvStore, key: &str) -> Result<()> {
    let Some(link) = store.get(key).json::<Link>().await? else {
        return Ok(());
    };
    let discord = fresh_discord_tokens(env, link.discord).await?;
    let helped = crate::support_scan::helped_threads(store, &link.discord_id).await;
    let found = standing(&link.github_token, &link.github_login, helped).await?;
    push_role_connection(env, &discord, &link.github_login, found).await?;
    crate::badges::remember(store, &link.discord_id, found).await?;
    let refreshed = Link { discord, ..link };
    store
        .put(key, serde_json::to_string(&refreshed)?)?
        .execute()
        .await?;
    Ok(())
}

async fn refresh_batch(env: &Env) -> Result<()> {
    let store = env.kv("LINKS")?;
    let cursor = store.get("refresh-cursor").text().await?;
    let mut listing = store.list().prefix("link:".into()).limit(REFRESH_BATCH);
    if let Some(cursor) = cursor {
        listing = listing.cursor(cursor);
    }
    let listed = listing.execute().await?;
    for key in &listed.keys {
        if let Err(error) = refresh_link(env, &store, &key.name).await {
            console_error(&format!(
                "Failed to refresh linked roles {}: {error}",
                key.name
            ));
        }
    }
    match listed.cursor.filter(|_| !listed.list_complete) {
        Some(next) => store.put("refresh-cursor", next)?.execute().await?,
        None => store.delete("refresh-cursor").await?,
    }
    Ok(())
}

pub(crate) fn console_error(message: &str) {
    worker::console_error!("{message}");
}

pub async fn refresh(env: &Env) {
    if let Err(error) = register_metadata(env).await {
        console_error(&format!("Failed to register linked role metadata: {error}"));
    }
    if let Err(error) = refresh_batch(env).await {
        console_error(&format!("Failed to refresh linked roles: {error}"));
    }
}

pub fn routes(router: Router<'_, ()>) -> Router<'_, ()> {
    router
        .get_async("/linked-roles", start)
        .get_async("/discord/callback", discord_callback)
        .get_async("/github/callback", github_callback)
}
