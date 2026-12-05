use crate::app::links::percent_decoded;

const COMPRESSION_PARAMETER: &str = "compress";

pub fn is_compression_parameter(name: &str) -> bool {
    percent_decoded(name).eq_ignore_ascii_case(COMPRESSION_PARAMETER)
}

pub fn without_compression(address: &str) -> Option<String> {
    let (before_fragment, fragment) = match address.split_once('#') {
        Some((before, fragment)) => (before, Some(fragment)),
        None => (address, None),
    };
    let (base, query) = before_fragment.split_once('?')?;
    let parameters: Vec<&str> = query.split('&').collect();
    let kept: Vec<&str> = parameters
        .iter()
        .copied()
        .filter(|parameter| !is_compression_parameter(parameter.split('=').next().unwrap_or_default()))
        .collect();
    if kept.len() == parameters.len() {
        return None;
    }
    let mut changed = base.to_owned();
    if !kept.is_empty() {
        changed.push('?');
        changed.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        changed.push('#');
        changed.push_str(fragment);
    }
    Some(changed)
}
