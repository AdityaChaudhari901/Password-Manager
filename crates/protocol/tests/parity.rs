use password_manager_protocol::{ErrorCode, parse_request, parse_response};
use serde_json::{Value, json};

#[test]
fn shared_requests_follow_the_v1_contract() -> serde_json::Result<()> {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/protocol.json"))?;
    for message in fixtures["requests"]["valid"].as_array().unwrap() {
        let parsed = parse_request(&serde_json::to_vec(message)?).expect("accepted fixture");
        assert_eq!(serde_json::to_value(parsed)?, *message);
    }
    for message in fixtures["requests"]["invalid"].as_array().unwrap() {
        assert_eq!(
            parse_request(&serde_json::to_vec(message)?).unwrap_err(),
            ErrorCode::InvalidInput,
            "{message}"
        );
    }
    for message in fixtures["requests"]["mismatch"].as_array().unwrap() {
        assert_eq!(
            parse_request(&serde_json::to_vec(message)?).unwrap_err(),
            ErrorCode::ProtocolMismatch
        );
    }
    Ok(())
}

#[test]
fn shared_responses_follow_the_v1_contract() -> serde_json::Result<()> {
    let fixtures: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/protocol.json"))?;
    for message in fixtures["responses"]["valid"].as_array().unwrap() {
        let parsed = parse_response(&serde_json::to_vec(message)?).expect("accepted fixture");
        assert_eq!(serde_json::to_value(parsed)?, *message);
    }
    for (code, message) in fixtures["errors"].as_object().unwrap() {
        let value =
            json!({"version":1,"id":"id","ok":false,"error":{"code":code,"message":message}});
        let parsed = parse_response(&serde_json::to_vec(&value)?).expect("accepted error fixture");
        assert_eq!(serde_json::to_value(parsed)?, value);
    }
    for message in fixtures["responses"]["invalid"].as_array().unwrap() {
        assert_eq!(
            parse_response(&serde_json::to_vec(message)?).unwrap_err(),
            ErrorCode::InvalidInput,
            "{message}"
        );
    }
    for message in fixtures["responses"]["mismatch"].as_array().unwrap() {
        assert_eq!(
            parse_response(&serde_json::to_vec(message)?).unwrap_err(),
            ErrorCode::ProtocolMismatch
        );
    }
    Ok(())
}

#[test]
fn rust_boundary_rejects_invalid_json_and_checks_byte_limit() {
    for input in [
        b"broken JSON".as_slice(),
        b"\xff",
        br#"{"version":1,"version":1,"id":"id","op":"ping","payload":{}}"#,
        br#"{"version":1,"id":"id","op":"ping","payload":{}} true"#,
    ] {
        assert_eq!(parse_request(input).unwrap_err(), ErrorCode::InvalidInput);
    }
    for input in [
        b"broken JSON".as_slice(),
        br#"{"version":1,"id":"id","ok":true,"ok":false,"result":"pong"}"#,
    ] {
        assert_eq!(parse_response(input).unwrap_err(), ErrorCode::InvalidInput);
    }

    let mut request = br#"{"version":1,"id":"id","op":"ping","payload":{}}"#.to_vec();
    let mut response = br#"{"version":1,"id":"id","ok":true,"result":"pong"}"#.to_vec();
    request.resize(1024, b' ');
    response.resize(1024, b' ');
    assert!(parse_request(&request).is_ok());
    assert!(parse_response(&response).is_ok());
    request.push(b' ');
    response.push(b' ');
    assert_eq!(
        parse_request(&request).unwrap_err(),
        ErrorCode::InvalidInput
    );
    assert_eq!(
        parse_response(&response).unwrap_err(),
        ErrorCode::InvalidInput
    );
}
