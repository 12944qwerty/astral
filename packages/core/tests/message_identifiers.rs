use astral_core::wire::message_menu::{is_message_boundary, message_of_identifier};

#[test]
fn message_identifiers_name_their_message() {
    assert_eq!(
        message_of_identifier(b"message.author:1447001234567890123"),
        1_447_001_234_567_890_123
    );
    assert_eq!(
        message_of_identifier(b"message.timestamp:1447001234567890123"),
        1_447_001_234_567_890_123
    );
    assert_eq!(message_of_identifier(b"message.reply:1447001234567890123"), 0);
    assert_eq!(message_of_identifier(b"message.content:"), 0);
}

#[test]
fn rows_and_contents_bound_a_message() {
    assert!(is_message_boundary(b"message-row"));
    assert!(is_message_boundary(b"message.content:1447001234567890123"));
    assert!(!is_message_boundary(b"message.author:1447001234567890123"));
}
