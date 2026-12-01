use astral_core::discord::settings_override;
use astral_core::lua::host::install::{decode_base64, encode_base64};
use serde_json::json;

#[test]
fn overrides_apply_to_incoming_settings_and_record_the_original() {
    let original = encode_base64(&[0x6a, 0x02, 0x70, 0x01]);
    assert!(settings_override::set("astral.test", vec![6, 11, 1], 1).unwrap());
    assert!(settings_override::active());
    let mut ready = json!({ "user_settings_proto": original });
    assert!(settings_override::rewrite_event("READY", &mut ready));
    let applied = decode_base64(ready["user_settings_proto"].as_str().unwrap()).unwrap();
    assert!(applied.windows(4).any(|window| window == [0x5a, 0x02, 0x08, 0x01]));

    let mut partial = json!({ "partial": true, "settings": { "type": 2, "proto": original } });
    assert!(!settings_override::rewrite_event("USER_SETTINGS_PROTO_UPDATE", &mut partial));

    assert!(settings_override::set("astral.test", vec![0], 1).is_err());
    assert!(settings_override::clear_plugin("astral.test"));
    assert!(!settings_override::active());
    let mut untouched = json!({ "user_settings_proto": original });
    assert!(!settings_override::rewrite_event("READY", &mut untouched));
}
