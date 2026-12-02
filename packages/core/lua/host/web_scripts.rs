use serde_json::Value;

pub const MAX_SCRIPTS: usize = 8;
pub const MAX_HOSTS: usize = 16;
pub const MAX_SCRIPT_BYTES: usize = 512 << 10;
const MAX_HOST_BYTES: usize = 253;

#[derive(Clone)]
pub struct WebScript {
    pub hosts: Vec<String>,
    pub script: String,
}

pub fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST_BYTES
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-')
}

fn host_check(hosts: &[String]) -> String {
    hosts
        .iter()
        .map(|host| format!("on({})", Value::String(host.clone())))
        .collect::<Vec<_>>()
        .join("||")
}

pub fn document_script(scripts: &[WebScript]) -> String {
    if scripts.is_empty() {
        return String::new();
    }
    let mut body =
        String::from("(function(){var host=location.hostname;function on(domain){return host===domain||host.endsWith('.'+domain);}\n");
    for script in scripts {
        body.push_str(&format!(
            "if({}){{try{{(function(){{\n{}\n}})();}}catch(error){{}}}}\n",
            host_check(&script.hosts),
            script.script
        ));
    }
    body.push_str("})();");
    body
}

pub fn running_document_script() -> String {
    let _held = super::lock();
    let scripts: Vec<WebScript> = super::plugins()
        .into_iter()
        .filter(|plugin| unsafe { (**plugin).running() })
        .flat_map(|plugin| unsafe { (*plugin).web_scripts.clone() })
        .collect();
    document_script(&scripts)
}
