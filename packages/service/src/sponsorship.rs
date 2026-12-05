use serde_json::{Map, Value, json};

const FUNDING: &str = include_str!("../../../.github/FUNDING.yml");
const SPONSORED_ORGANIZATION: &str = "astral-app";

pub fn funding_accounts(funding: &str) -> Vec<String> {
    let Some(line) = funding
        .lines()
        .find_map(|line| line.trim().strip_prefix("github:"))
    else {
        return Vec::new();
    };
    line.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|login| {
            login
                .trim()
                .trim_matches(|quote| quote == '"' || quote == '\'')
                .to_owned()
        })
        .filter(|login| !login.is_empty())
        .collect()
}

pub fn sponsored_accounts() -> Vec<String> {
    let mut accounts = vec![SPONSORED_ORGANIZATION.to_owned()];
    accounts.extend(funding_accounts(FUNDING));
    accounts.dedup();
    accounts
}

pub fn query(accounts: &[String]) -> Value {
    let parameters: Vec<String> = (0..accounts.len())
        .map(|index| format!("$login{index}:String!"))
        .collect();
    let fields: Vec<String> = (0..accounts.len())
        .map(|index| format!("account{index}:repositoryOwner(login:$login{index}){{...on Sponsorable{{viewerIsSponsoring}}}}"))
        .collect();
    let variables: Map<String, Value> = accounts
        .iter()
        .enumerate()
        .map(|(index, login)| (format!("login{index}"), json!(login)))
        .collect();
    json!({
        "query": format!("query({}){{{}}}", parameters.join(","), fields.join(" ")),
        "variables": variables,
    })
}

pub fn sponsors_any(answer: &Value) -> bool {
    answer
        .get("data")
        .and_then(Value::as_object)
        .is_some_and(|accounts| {
            accounts.values().any(|account| {
                account.get("viewerIsSponsoring").and_then(Value::as_bool) == Some(true)
            })
        })
}
