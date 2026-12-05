use astral_core::network::gateway_zstd::GatewayTranscoder;

fn server_stream(messages: &[&str]) -> Vec<Vec<u8>> {
    let mut server = GatewayTranscoder::new().expect("server");
    messages
        .iter()
        .map(|message| server.encode(message.as_bytes()).expect("encode"))
        .collect()
}

#[test]
fn transcodes_a_zstd_stream_message_by_message() {
    let messages = [
        r#"{"op":10,"d":{"heartbeat_interval":41250}}"#,
        r#"{"op":0,"t":"MESSAGE_CREATE","d":{"content":"hello"}}"#,
        r#"{"op":0,"t":"MESSAGE_CREATE","d":{"content":"hello again"}}"#,
    ];
    let frames = server_stream(&messages);
    let mut proxy = GatewayTranscoder::new().expect("proxy");
    let mut client = GatewayTranscoder::new().expect("client");
    for (frame, message) in frames.iter().zip(messages) {
        let forwarded = proxy
            .transcode(frame, |text| {
                assert_eq!(text, message);
                text.replace("hello", "bye")
            })
            .expect("transcode");
        let received = String::from_utf8(client.decode(&forwarded).expect("client decode")).expect("utf8");
        assert_eq!(received, message.replace("hello", "bye"));
    }
}

#[test]
fn decodes_frames_larger_than_one_chunk() {
    let large = format!(r#"{{"op":0,"t":"READY","d":{{"blob":"{}"}}}}"#, "x".repeat(300_000));
    let frames = server_stream(&[&large]);
    let mut proxy = GatewayTranscoder::new().expect("proxy");
    assert_eq!(proxy.decode(&frames[0]).expect("decode").len(), large.len());
}
