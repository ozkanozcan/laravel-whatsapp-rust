//! Request URLs, payloads, recipients, error helpers, retries, redaction and credential checks, driven by
//! `fixtures/whatsapp.json`, which the PHP package runs too. Requests go to a local wiremock server.

use std::time::Duration;

use laravel_whatsapp::{ApiError, BotConfig, ChannelError, Error, WhatsappBot, WhatsappMessage};
use serde_json::{Value, json};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture() -> Value {
    serde_json::from_str(include_str!("../fixtures/whatsapp.json")).expect("the fixture should be valid JSON")
}

fn cases(name: &str) -> Vec<Value> {
    fixture()[name]
        .as_array()
        .unwrap_or_else(|| panic!("fixture section [{name}] should be an array"))
        .clone()
}

fn text(value: &Value, key: &str) -> String {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("[{key}] should be a string in {value}"))
        .to_owned()
}

fn optional(value: &Value, key: &str) -> Option<String> {
    value[key].as_str().map(str::to_owned)
}

fn accepted() -> Value {
    json!({ "messaging_product": "whatsapp", "messages": [{ "id": "wamid.abc123" }] })
}

fn response(status: u64, body: &Value) -> ResponseTemplate {
    let template = ResponseTemplate::new(u16::try_from(status).unwrap());

    match body {
        Value::Null => template,
        Value::String(raw) => template.set_body_string(raw.clone()),
        other => template.set_body_json(other.clone()),
    }
}

/// A mock server that answers every request with the given responses, in order.
async fn server_with(responses: &[(u64, Value)]) -> MockServer {
    let server = MockServer::start().await;

    for (status, body) in responses {
        Mock::given(any())
            .respond_with(response(*status, body))
            .up_to_n_times(1)
            .mount(&server)
            .await;
    }

    server
}

fn bot_for(server: &MockServer, token: &str, phone_number_id: &str, retry_times: u32) -> WhatsappBot {
    let config = BotConfig::new(phone_number_id, token)
        .api_url(format!("{}/v27.0", server.uri()))
        .retry(retry_times, Duration::ZERO);

    WhatsappBot::new(config).unwrap()
}

fn message_from(ops: &[Value]) -> WhatsappMessage {
    let mut message = WhatsappMessage::new();

    for op in ops {
        message = match op["op"].as_str().unwrap() {
            "create" => WhatsappMessage::create(text(op, "text")),
            "text" => message.text(text(op, "text")),
            "content" => message.content(text(op, "text")),
            "to" => message.to(text(op, "value")),
            "preview" => message.preview(op["value"].as_bool().unwrap()),
            "template" => message.template(
                text(op, "name"),
                text(op, "language"),
                op["components"].as_array().unwrap().clone(),
            ),
            other => panic!("unknown message op [{other}]"),
        };
    }

    message
}

async fn call(bot: &WhatsappBot, name: &str, args: &Value) -> laravel_whatsapp::Result<Value> {
    let to = optional(args, "to").unwrap_or_else(|| "+905551234567".to_owned());
    let url = optional(args, "url").unwrap_or_default();
    let caption = optional(args, "caption");
    let caption = caption.as_deref();

    match name {
        "send_message" => match args["message"].as_array() {
            Some(ops) => bot.send_message(&to, message_from(ops)).await,
            None => {
                bot.send_message(&to, optional(args, "text").unwrap_or_else(|| "Hello".to_owned()))
                    .await
            }
        },
        "send_template" => {
            let components = args["components"].as_array().cloned().unwrap_or_default();

            bot.send_template(&to, &text(args, "name"), &text(args, "language"), components)
                .await
        }
        "send_image" => bot.send_image(&to, &url, caption).await,
        "send_document" => {
            bot.send_document(&to, &url, caption, optional(args, "filename").as_deref())
                .await
        }
        "send_audio" => bot.send_audio(&to, &url).await,
        "send_video" => bot.send_video(&to, &url, caption).await,
        "request" => {
            bot.request("GET", &format!("{}/v27.0/x", "http://127.0.0.1:1"), json!({}))
                .await
        }
        other => panic!("unknown call [{other}]"),
    }
}

fn api_error(error: Error) -> ApiError {
    match error {
        Error::Api(error) => error,
        other => panic!("expected an API error, got {other:?}"),
    }
}

#[tokio::test]
async fn request_urls_follow_the_fixture() {
    let fixture = fixture();
    let default_url = text(&fixture, "default_api_url");

    assert_eq!(BotConfig::default().api_url, default_url);
    assert_eq!(laravel_whatsapp::DEFAULT_API_URL, default_url);

    for case in cases("urls") {
        let id = text(&case, "id");
        let expected = reqwest::Url::parse(&text(&case, "expected_url")).unwrap();

        let Some(api_url) = optional(&case, "api_url") else {
            // The default: the configured URL plus the endpoint must be the expected URL.
            let bot = WhatsappBot::new(BotConfig::new(text(&case, "phone_number_id"), "t")).unwrap();

            assert_eq!(
                format!("{}/{}/messages", bot.config().api_url, text(&case, "phone_number_id")),
                expected.as_str(),
                "{id}"
            );

            continue;
        };

        let server = server_with(&[(200, accepted())]).await;
        let path = reqwest::Url::parse(&api_url).unwrap().path().to_owned();
        let config = BotConfig::new(text(&case, "phone_number_id"), "t")
            .api_url(format!("{}{path}", server.uri()))
            .retry(0, Duration::ZERO);

        WhatsappBot::new(config)
            .unwrap()
            .send_message("+905551234567", "Hi")
            .await
            .unwrap();

        let requests = server.received_requests().await.unwrap();

        assert_eq!(requests[0].method.as_str(), "POST", "{id}");
        assert_eq!(requests[0].url.path(), expected.path(), "{id}");
    }
}

#[tokio::test]
async fn payloads_follow_the_fixture() {
    let fixture = fixture();
    let authorization = &fixture["authorization"];

    for case in cases("payloads") {
        let id = text(&case, "id");
        let server = server_with(&[(200, accepted())]).await;
        let bot = bot_for(&server, &text(authorization, "access_token"), "1234567890", 0);

        let result = call(&bot, &text(&case, "call"), &case["args"]).await;

        assert_eq!(result.unwrap(), accepted(), "{id}");

        let requests = server.received_requests().await.unwrap();

        assert_eq!(requests.len(), 1, "{id}");
        assert_eq!(requests[0].method.as_str(), "POST", "{id}");
        assert_eq!(requests[0].url.path(), "/v27.0/1234567890/messages", "{id}");
        assert_eq!(
            requests[0].headers.get("authorization").unwrap().to_str().unwrap(),
            text(authorization, "expected_header"),
            "{id}"
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&requests[0].body).unwrap(),
            case["expected_body"],
            "{id}"
        );
    }
}

#[test]
fn message_payloads_follow_the_fixture() {
    for case in cases("messages") {
        let id = text(&case, "id");
        let message = message_from(case["ops"].as_array().unwrap());

        assert_eq!(message.to_array(), case["expected_payload"], "{id}");
        assert_eq!(message.is_template(), case["is_template"].as_bool().unwrap(), "{id}");
        assert_eq!(message.get_to().map(str::to_owned), optional(&case, "to"), "{id}");
    }
}

#[test]
fn recipients_follow_the_fixture() {
    for case in cases("recipients") {
        let id = text(&case, "id");
        let mut config = BotConfig::new("1234567890", "t");
        config.to = optional(&case, "config_to");

        let bot = WhatsappBot::new(config).unwrap();
        let mut message = WhatsappMessage::create("Hi");

        if let Some(to) = optional(&case, "message_to") {
            message = message.to(to);
        }

        let resolved = bot.resolve_recipient(optional(&case, "route").as_deref(), &message);
        let expected = &case["expected"];

        match expected["error"].as_str() {
            Some("missing_recipient") => assert!(
                matches!(resolved, Err(Error::Channel(ChannelError::MissingRecipient))),
                "{id}"
            ),
            Some(other) => panic!("unknown error kind [{other}]"),
            None => assert_eq!(resolved.unwrap(), text(expected, "to"), "{id}"),
        }
    }
}

#[test]
fn error_helpers_follow_the_fixture() {
    for case in cases("error_helpers") {
        let id = text(&case, "id");
        let mut error = ApiError::new("boom", case["code"].as_i64().unwrap());

        if let Some(status) = case["http_status"].as_u64() {
            error = error.with_http_status(u16::try_from(status).unwrap());
        }

        let expected = &case["expected"];
        let helpers = [
            ("is_rate_limit", error.is_rate_limit()),
            ("is_invalid_token", error.is_invalid_token()),
            ("is_invalid_phone_number", error.is_invalid_phone_number()),
            (
                "is_phone_number_not_on_whatsapp",
                error.is_phone_number_not_on_whatsapp(),
            ),
            ("is_recipient_not_allowed", error.is_recipient_not_allowed()),
            ("is_outside_message_window", error.is_outside_message_window()),
        ];

        assert_eq!(helpers.len(), expected.as_object().unwrap().len(), "{id}");

        for (name, actual) in helpers {
            assert_eq!(actual, expected[name].as_bool().unwrap(), "{id}: {name}");
        }

        assert_eq!(error.to_string(), text(&case, "message"), "{id}");
    }
}

#[tokio::test]
async fn responses_and_retries_follow_the_fixture() {
    for case in cases("responses") {
        let id = text(&case, "id");
        let responses: Vec<(u64, Value)> = case["responses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| (item["status"].as_u64().unwrap(), item["body"].clone()))
            .collect();
        let server = server_with(&responses).await;
        let retry_times = u32::try_from(case["retry_times"].as_u64().unwrap()).unwrap();
        let bot = bot_for(&server, "dummy_token_abc", "1234567890", retry_times);

        let result = bot.send_message("+905551234567", "Hello").await;
        let requests = server.received_requests().await.unwrap().len();
        let expected = &case["expected"];

        assert_eq!(requests as u64, case["expected_requests"].as_u64().unwrap(), "{id}");

        match expected["result"].as_str().unwrap() {
            "ok" => assert_eq!(result.unwrap(), expected["body"], "{id}"),
            "api_error" => {
                let error = api_error(result.unwrap_err());

                assert_eq!(Some(error.code()), expected["code"].as_i64(), "{id}");
                assert_eq!(
                    error.http_status().map(u64::from),
                    expected["http_status"].as_u64(),
                    "{id}"
                );
                assert_eq!(error.sub_code(), expected["sub_code"].as_i64(), "{id}");
                assert_eq!(error.description(), text(expected, "description"), "{id}");
            }
            other => panic!("unknown result [{other}]"),
        }
    }
}

#[tokio::test]
async fn tokens_are_redacted_as_the_fixture_says() {
    for case in cases("redaction") {
        let id = text(&case, "id");
        let token = text(&case, "access_token");
        let server = server_with(&[(case["status"].as_u64().unwrap(), case["body"].clone())]).await;
        let bot = bot_for(&server, &token, "1234567890", 0);

        let error = api_error(bot.send_message("+905551234567", "Hi").await.unwrap_err());

        assert_eq!(error.description(), text(&case, "expected_description"), "{id}");
        assert!(!error.to_string().contains(&token), "{id}");
    }
}

#[tokio::test]
async fn credentials_are_checked_as_the_fixture_says() {
    for case in cases("credentials") {
        let id = text(&case, "id");
        let server = server_with(&[(200, accepted())]).await;
        let bot = bot_for(
            &server,
            &text(&case, "access_token"),
            &text(&case, "phone_number_id"),
            0,
        );

        let error = call(
            &bot,
            &text(&case, "call"),
            &json!({ "url": "https://example.com/a", "name": "n", "language": "en" }),
        )
        .await
        .unwrap_err();

        match text(&case, "expected_error").as_str() {
            "missing_token" => assert!(matches!(error, Error::Channel(ChannelError::MissingToken)), "{id}"),
            "missing_phone_number_id" => {
                assert!(
                    matches!(error, Error::Channel(ChannelError::MissingPhoneNumberId)),
                    "{id}"
                );
            }
            other => panic!("unknown error kind [{other}]"),
        }

        assert!(error.to_string().contains(&text(&case, "message_contains")), "{id}");
        assert_eq!(
            server.received_requests().await.unwrap().len() as u64,
            case["expected_requests"].as_u64().unwrap(),
            "{id}"
        );
    }
}

#[tokio::test]
async fn raw_requests_follow_the_fixture() {
    for case in cases("raw_requests") {
        let id = text(&case, "id");
        let server = server_with(&[(200, accepted())]).await;
        let bot = bot_for(&server, "dummy_token_abc", "1234567890", 0);
        let endpoint = format!("{}{}", server.uri(), text(&case, "path"));

        let result = bot
            .request(&text(&case, "method"), &endpoint, case["payload"].clone())
            .await
            .unwrap();

        assert_eq!(result, accepted(), "{id}");

        let requests = server.received_requests().await.unwrap();
        let expected = &case["expected"];

        assert_eq!(requests[0].method.as_str(), text(expected, "method"), "{id}");
        assert_eq!(requests[0].url.path(), text(&case, "path"), "{id}");
        assert_eq!(
            requests[0].headers.get("authorization").unwrap().to_str().unwrap(),
            text(expected, "authorization"),
            "{id}"
        );

        if let Some(query) = expected["query"].as_object() {
            let actual: serde_json::Map<String, Value> = requests[0]
                .url
                .query_pairs()
                .map(|(key, value)| (key.into_owned(), Value::String(value.into_owned())))
                .collect();

            assert_eq!(&actual, query, "{id}");
        }

        if expected.get("body").is_some() {
            assert_eq!(
                serde_json::from_slice::<Value>(&requests[0].body).unwrap(),
                expected["body"],
                "{id}"
            );
        }
    }
}
