use astral_service::sponsorship::{funding_accounts, query, sponsored_accounts, sponsors_any};
use serde_json::json;

#[test]
fn funding_lists_every_github_account_in_order() {
    assert_eq!(
        funding_accounts("github: [castdrian, \"marioparaschiv\"]\n"),
        ["castdrian", "marioparaschiv"]
    );
    assert_eq!(funding_accounts("github: castdrian\n"), ["castdrian"]);
    assert!(funding_accounts("ko_fi: someone\n").is_empty());
}

#[test]
fn the_organization_comes_first_then_the_funding_accounts() {
    let accounts = sponsored_accounts();
    assert_eq!(accounts.first().map(String::as_str), Some("astral-app"));
    assert!(accounts.iter().any(|login| login == "castdrian"));
    assert!(accounts.iter().any(|login| login == "marioparaschiv"));
}

#[test]
fn the_query_asks_each_account_with_its_own_variable() {
    let body = query(&["a".to_owned(), "b".to_owned()]);
    let text = body["query"].as_str().unwrap_or_default();
    assert!(text.starts_with("query($login0:String!,$login1:String!)"));
    assert!(text.contains("account1:repositoryOwner(login:$login1)"));
    assert_eq!(body["variables"]["login1"], "b");
}

#[test]
fn sponsoring_any_account_counts() {
    assert!(sponsors_any(
        &json!({"data": {"account0": {"viewerIsSponsoring": false}, "account1": {"viewerIsSponsoring": true}}})
    ));
    assert!(!sponsors_any(
        &json!({"data": {"account0": {"viewerIsSponsoring": false}, "account1": {}}})
    ));
    assert!(!sponsors_any(&json!({"errors": []})));
}
