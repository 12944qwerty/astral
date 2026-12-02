use astral_core::lua::host::web_scripts::{WebScript, document_script, valid_host};

#[test]
fn document_scripts_run_only_on_their_hosts() {
    assert_eq!(document_script(&[]), "");
    let script = document_script(&[WebScript {
        hosts: vec!["youtube.com".into(), "youtube-nocookie.com".into()],
        script: "window.ran = true;".into(),
    }]);
    assert!(script.starts_with("(function(){var host=location.hostname;"));
    assert!(script.contains(r#"if(on("youtube.com")||on("youtube-nocookie.com")){try{(function(){"#));
    assert!(script.contains("window.ran = true;"));
    assert!(script.ends_with("})();"));
    assert!(valid_host("youtube.com"));
    assert!(!valid_host("YouTube.com"));
    assert!(!valid_host(".youtube.com"));
    assert!(!valid_host("you tube.com"));
}
