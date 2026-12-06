use astral_service::support::{
    ForumReply, answers, helpers, issue_search, solved_tag, with_thread,
};

fn reply(author_id: &str, marked_by_owner: bool) -> ForumReply {
    ForumReply {
        author_id: author_id.to_owned(),
        author_bot: false,
        marked_by_owner,
    }
}

#[test]
fn an_open_thread_credits_only_replies_the_owner_marked() {
    let found = helpers(
        "owner",
        false,
        &[reply("owner", true), reply("a", true), reply("b", false)],
    );
    assert_eq!(found.into_iter().collect::<Vec<_>>(), ["a"]);
}

#[test]
fn a_solved_thread_credits_every_other_human() {
    let bot = ForumReply {
        author_bot: true,
        ..reply("bot", true)
    };
    let found = helpers(
        "owner",
        true,
        &[
            reply("owner", false),
            reply("a", false),
            reply("b", false),
            bot,
            reply("a", false),
        ],
    );
    assert_eq!(found.into_iter().collect::<Vec<_>>(), ["a", "b"]);
}

#[test]
fn the_solved_tag_matches_by_name() {
    assert_eq!(
        solved_tag([("1", "iOS"), ("2", " Solved ")]),
        Some("2".to_owned())
    );
    assert_eq!(solved_tag([("1", "Human Required")]), None);
}

#[test]
fn answers_add_threads_and_issues() {
    assert_eq!(answers(2, 3), 5);
    assert_eq!(answers(0, 0), 0);
}

#[test]
fn issue_search_skips_the_members_own_issues() {
    assert_eq!(
        issue_search("someone", "astral-app/astral"),
        "repo:astral-app/astral is:issue is:closed reason:completed commenter:someone -author:someone"
    );
}

#[test]
fn threads_are_added_once_and_removed_when_no_longer_helped() {
    let threads = with_thread(vec!["1".to_owned()], "2", true);
    assert_eq!(threads, ["1", "2"]);
    assert_eq!(with_thread(threads.clone(), "2", true), ["1", "2"]);
    assert_eq!(with_thread(threads, "1", false), ["2"]);
}
