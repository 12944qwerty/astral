use astral_core::support::platform_codec::{Argument, Reply, decode_arguments, decode_reply, encode_arguments, encode_reply, reply_value};
use serde_json::json;

#[test]
fn round_trips_platform_arguments() {
    let arguments = json!([7, -1, 0.5, true, null, "text", { "title": "Sheet", "items": [1, 2] }, [3, "x"]]);
    assert_eq!(decode_arguments(&encode_arguments(&arguments)), arguments);
    assert_eq!(decode_arguments(&encode_arguments(&json!("single"))), json!(["single"]));
    assert_eq!(decode_arguments(b"\xff\xff"), json!([]));
}

#[test]
fn encodes_replies_without_json() {
    assert_eq!(decode_reply(&encode_reply(&json!({ "missing": true }))), Reply::Missing);
    assert_eq!(decode_reply(&encode_reply(&json!({ "threw": true }))), Reply::Threw);
    assert_eq!(
        decode_reply(&encode_reply(&json!({ "value": 42 }))),
        Reply::Value(Argument::Integer(42))
    );
    let Reply::Value(object) = decode_reply(&encode_reply(&json!({ "value": { "ok": true } }))) else {
        panic!("expected a value");
    };
    assert_eq!(reply_value(object), json!({ "ok": true }));
    assert!(encode_arguments(&json!([1_234_567, 2_345_678])).len() < "[1234567,2345678]".len());
}
