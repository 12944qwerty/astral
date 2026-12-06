use std::collections::BTreeSet;

pub const HELPED_EMOJI: &str = "✅";
pub const SOLVED_TAG: &str = "solved";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumReply {
    pub author_id: String,
    pub author_bot: bool,
    pub marked_by_owner: bool,
}

pub fn solved_tag<'a>(tags: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<String> {
    tags.into_iter()
        .find(|(_, name)| name.trim().eq_ignore_ascii_case(SOLVED_TAG))
        .map(|(id, _)| id.to_owned())
}

pub fn helpers(owner_id: &str, solved: bool, replies: &[ForumReply]) -> BTreeSet<String> {
    replies
        .iter()
        .filter(|reply| !reply.author_bot && reply.author_id != owner_id)
        .filter(|reply| solved || reply.marked_by_owner)
        .map(|reply| reply.author_id.clone())
        .collect()
}

pub fn answers(helped_threads: usize, solved_issues: u64) -> u64 {
    u64::try_from(helped_threads)
        .unwrap_or(u64::MAX)
        .saturating_add(solved_issues)
}

pub fn issue_search(login: &str, repository: &str) -> String {
    format!(
        "repo:{repository} is:issue is:closed reason:completed commenter:{login} -author:{login}"
    )
}

pub fn with_thread(mut threads: Vec<String>, thread_id: &str, helped: bool) -> Vec<String> {
    threads.retain(|known| known != thread_id);
    if helped {
        threads.push(thread_id.to_owned());
    }
    threads
}
