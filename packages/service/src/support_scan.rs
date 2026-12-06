use crate::linked_roles::{DISCORD_API, bearer, console_error, send_json};
use crate::support::{ForumReply, HELPED_EMOJI, helpers, solved_tag, with_thread};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use worker::{Env, Method, Result, kv::KvStore};

const GUILD: &str = "1575508337838006282";
const SUPPORT_FORUM: &str = "1575508341092913212";
const THREADS_PER_RUN: usize = 6;
const MESSAGES_PER_THREAD: u32 = 100;
const ARCHIVED_PAGE: u32 = 50;

#[derive(Deserialize)]
struct Tag {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Forum {
    #[serde(default)]
    available_tags: Vec<Tag>,
}

#[derive(Deserialize)]
struct Thread {
    id: String,
    parent_id: Option<String>,
    owner_id: Option<String>,
    last_message_id: Option<String>,
    #[serde(default)]
    applied_tags: Vec<String>,
}

#[derive(Deserialize)]
struct ThreadList {
    #[serde(default)]
    threads: Vec<Thread>,
}

#[derive(Deserialize)]
struct Author {
    id: String,
    #[serde(default)]
    bot: bool,
}

#[derive(Deserialize)]
struct Emoji {
    name: Option<String>,
}

#[derive(Deserialize)]
struct Reaction {
    emoji: Emoji,
}

#[derive(Deserialize)]
struct Message {
    id: String,
    author: Author,
    #[serde(default)]
    reactions: Vec<Reaction>,
}

#[derive(Deserialize)]
struct User {
    id: String,
}

#[derive(Serialize, Deserialize, Default)]
struct ScannedThread {
    last_message_id: String,
    solved: bool,
    helpers: BTreeSet<String>,
}

fn thread_key(thread_id: &str) -> String {
    format!("support-thread:{thread_id}")
}

pub fn user_key(discord_id: &str) -> String {
    format!("support-user:{discord_id}")
}

async fn discord<T: serde::de::DeserializeOwned>(token: &str, path: &str) -> Result<T> {
    send_json(
        &format!("{DISCORD_API}{path}"),
        Method::Get,
        bearer(token, "Bot")?,
        None,
    )
    .await
}

async fn forum_threads(token: &str) -> Result<Vec<Thread>> {
    let active: ThreadList = discord(token, &format!("/guilds/{GUILD}/threads/active")).await?;
    let archived: ThreadList = discord(
        token,
        &format!("/channels/{SUPPORT_FORUM}/threads/archived/public?limit={ARCHIVED_PAGE}"),
    )
    .await?;
    Ok(active
        .threads
        .into_iter()
        .chain(archived.threads)
        .filter(|thread| thread.parent_id.as_deref() == Some(SUPPORT_FORUM))
        .collect())
}

async fn marked_by_owner(
    token: &str,
    thread_id: &str,
    message: &Message,
    owner_id: &str,
) -> Result<bool> {
    if !message
        .reactions
        .iter()
        .any(|reaction| reaction.emoji.name.as_deref() == Some(HELPED_EMOJI))
    {
        return Ok(false);
    }
    let users: Vec<User> = discord(
        token,
        &format!(
            "/channels/{thread_id}/messages/{}/reactions/{}?limit=100",
            message.id,
            urlencoding(HELPED_EMOJI)
        ),
    )
    .await?;
    Ok(users.iter().any(|user| user.id == owner_id))
}

fn urlencoding(text: &str) -> String {
    text.bytes().map(|byte| format!("%{byte:02X}")).collect()
}

async fn replies(token: &str, thread: &Thread, owner_id: &str) -> Result<Vec<ForumReply>> {
    let messages: Vec<Message> = discord(
        token,
        &format!(
            "/channels/{}/messages?limit={MESSAGES_PER_THREAD}",
            thread.id
        ),
    )
    .await?;
    let mut found = Vec::with_capacity(messages.len());
    for message in &messages {
        let candidate = !message.author.bot && message.author.id != owner_id;
        let marked = candidate && marked_by_owner(token, &thread.id, message, owner_id).await?;
        found.push(ForumReply {
            author_id: message.author.id.clone(),
            author_bot: message.author.bot,
            marked_by_owner: marked,
        });
    }
    Ok(found)
}

async fn credit(
    store: &KvStore,
    thread_id: &str,
    before: &BTreeSet<String>,
    after: &BTreeSet<String>,
) -> Result<()> {
    for user in before.symmetric_difference(after) {
        let key = user_key(user);
        let threads = store
            .get(&key)
            .json::<Vec<String>>()
            .await?
            .unwrap_or_default();
        let updated = with_thread(threads, thread_id, after.contains(user));
        store
            .put(&key, serde_json::to_string(&updated)?)?
            .execute()
            .await?;
    }
    Ok(())
}

async fn scan_thread(
    token: &str,
    store: &KvStore,
    thread: &Thread,
    solved_id: Option<&str>,
) -> Result<bool> {
    let (Some(owner_id), Some(last)) = (
        thread.owner_id.as_deref(),
        thread.last_message_id.as_deref(),
    ) else {
        return Ok(false);
    };
    let solved = solved_id.is_some_and(|id| thread.applied_tags.iter().any(|tag| tag == id));
    let key = thread_key(&thread.id);
    let previous = store
        .get(&key)
        .json::<ScannedThread>()
        .await?
        .unwrap_or_default();
    if previous.last_message_id == last && previous.solved == solved {
        return Ok(false);
    }
    let found = helpers(owner_id, solved, &replies(token, thread, owner_id).await?);
    credit(store, &thread.id, &previous.helpers, &found).await?;
    let scanned = ScannedThread {
        last_message_id: last.to_owned(),
        solved,
        helpers: found,
    };
    store
        .put(&key, serde_json::to_string(&scanned)?)?
        .execute()
        .await?;
    Ok(true)
}

async fn scan_batch(env: &Env) -> Result<()> {
    let token = env.secret("DISCORD_BOT_TOKEN")?.to_string();
    let store = env.kv("LINKS")?;
    let forum: Forum = discord(&token, &format!("/channels/{SUPPORT_FORUM}")).await?;
    let solved_id = solved_tag(
        forum
            .available_tags
            .iter()
            .map(|tag| (tag.id.as_str(), tag.name.as_str())),
    );
    let mut scanned = 0;
    for thread in forum_threads(&token).await? {
        if scanned >= THREADS_PER_RUN {
            break;
        }
        match scan_thread(&token, &store, &thread, solved_id.as_deref()).await {
            Ok(true) => scanned += 1,
            Ok(false) => {}
            Err(error) => console_error(&format!(
                "Failed to scan support thread {}: {error}",
                thread.id
            )),
        }
    }
    Ok(())
}

pub async fn helped_threads(store: &KvStore, discord_id: &str) -> usize {
    store
        .get(&user_key(discord_id))
        .json::<Vec<String>>()
        .await
        .ok()
        .flatten()
        .map_or(0, |threads| threads.len())
}

pub async fn scan(env: &Env) {
    if let Err(error) = scan_batch(env).await {
        console_error(&format!(
            "Failed to scan the support forum {SUPPORT_FORUM}: {error}"
        ));
    }
}
