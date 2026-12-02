//! Port of the PHP `WhatsappBotTest` plus the Cloud API payloads of every send method.
//! Every request goes to a local wiremock server, never to Meta.

use std::time::Duration;

use laravel_whatsapp::{ApiError, BotConfig, ChannelError, Error, WhatsappBot, WhatsappMessage};
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "test_access_token";
const PHONE_ID: &str = "1234567890";

fn config(server: &MockServer) -> BotConfig {
    BotConfig::new(PHONE_ID, TOKEN)
        .api_url(format!("{}/v27.0", server.uri()))
        .retry(0, Duration::ZERO)
}

fn bot(server: &MockServer) -> WhatsappBot {
    WhatsappBot::new(config(server)).unwrap()
}

fn accepted() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "messaging_product": "whatsapp",
        "contacts": [{ "input": "+905551234567", "wa_id": "905551234567" }],
        "messages": [{ "id": "wamid.abc123" }],
    }))
}

fn meta_error(status: u16, code: i64, message: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({
        "error": { "message": message, "type": "OAuthException", "code": code, "fbtrace_id": "abc" },
    }))
}

async fn mount_messages(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path(format!("/v27.0/{PHONE_ID}/messages")))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(accepted())
        .expect(1)
        .mount(server)
        .await;
}

async fn received_body(server: &MockServer) -> Value {
    let requests = server.received_requests().await.unwrap();

    serde_json::from_slice(&requests[0].body).unwrap()
}

#[tokio::test]
async fn missing_token_returns_channel_error_without_calling_meta() {
    let server = MockServer::start().await;
    let mut settings = config(&server);
    settings.access_token = String::new();

    let bot = WhatsappBot::new(settings).unwrap();
    let error = bot
        .send_message("+905551234567", WhatsappMessage::create("Hello"))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingToken)));
    assert!(error.to_string().contains("WHATSAPP_ACCESS_TOKEN"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn missing_phone_number_id_returns_channel_error_without_calling_meta() {
    let server = MockServer::start().await;
    let mut settings = config(&server);
    settings.phone_number_id = String::new();

    let bot = WhatsappBot::new(settings).unwrap();
    let error = bot
        .send_message("+905551234567", WhatsappMessage::create("Hello"))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingPhoneNumberId)));
    assert!(error.to_string().contains("WHATSAPP_PHONE_NUMBER_ID"));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[test]
fn api_error_helpers() {
    let too_many = ApiError::new("Too Many Requests", 429);
    let unauthorized = ApiError::new("Unauthorized", 401);
    let invalid_number = ApiError::new("Invalid phone number", 131_009);
    let not_on_whatsapp = ApiError::new("Message undeliverable", 131_026);
    let not_allowed = ApiError::new("Not in allowed list", 131_030);
    let outside_window = ApiError::new("Outside window", 131_047);

    assert!(too_many.is_rate_limit());
    assert!(!too_many.is_invalid_token());

    assert!(unauthorized.is_invalid_token());
    assert!(!unauthorized.is_rate_limit());

    assert!(invalid_number.is_invalid_phone_number());
    assert!(not_on_whatsapp.is_phone_number_not_on_whatsapp());
    assert!(not_allowed.is_recipient_not_allowed());
    assert!(outside_window.is_outside_message_window());

    assert_eq!(too_many.description(), "Too Many Requests");
    assert_eq!(too_many.code(), 429);
    assert_eq!(too_many.to_string(), "WhatsApp API Error [429]: Too Many Requests");
}

#[test]
fn meta_specific_codes_are_recognised() {
    assert!(ApiError::new("Expired", 190).is_invalid_token());
    assert!(ApiError::new("Throughput", 130_429).is_rate_limit());
    assert!(ApiError::new("WABA", 80_007).is_rate_limit());
    assert!(ApiError::new("x", 100).with_http_status(429).is_rate_limit());
    assert!(ApiError::new("x", 100).with_http_status(401).is_invalid_token());
    assert!(!ApiError::new("x", 100).is_rate_limit());
}

#[test]
fn api_error_sub_code() {
    let error = ApiError::new("Error with subcode", 130_000).with_sub_code(2_494_010);

    assert_eq!(error.sub_code(), Some(2_494_010));
}

#[test]
fn api_error_sub_code_is_none_when_not_provided() {
    assert_eq!(ApiError::new("Error", 400).sub_code(), None);
}

#[test]
fn channel_error_factories() {
    assert!(
        ChannelError::missing_token()
            .to_string()
            .contains("WHATSAPP_ACCESS_TOKEN")
    );
    assert!(
        ChannelError::missing_phone_number_id()
            .to_string()
            .contains("WHATSAPP_PHONE_NUMBER_ID")
    );
    assert!(ChannelError::missing_recipient().to_string().contains("phone number"));
    assert!(
        ChannelError::invalid_notifiable("App::Models::User")
            .to_string()
            .contains("App::Models::User")
    );
}

#[test]
fn debug_output_never_contains_the_token() {
    let server_less = BotConfig::new(PHONE_ID, TOKEN).proxy("http://user:secret@proxy.example:8080");
    let bot = WhatsappBot::new(server_less.clone()).unwrap();

    for text in [format!("{server_less:?}"), format!("{bot:?}")] {
        assert!(!text.contains(TOKEN));
        assert!(!text.contains("secret"));
    }
}

#[tokio::test]
async fn sends_a_text_message() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    let answer = bot(&server)
        .send_message("+905551234567", WhatsappMessage::create("Hello").preview(false))
        .await
        .unwrap();

    assert_eq!(answer["messages"][0]["id"], "wamid.abc123");
    assert_eq!(
        received_body(&server).await,
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": "+905551234567",
            "type": "text",
            "text": { "body": "Hello", "preview_url": false },
        })
    );
}

#[tokio::test]
async fn a_plain_string_is_sent_without_preview() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_message("+905551234567", "Hello World!")
        .await
        .unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["text"]["body"], "Hello World!");
    assert_eq!(body["text"]["preview_url"], false);
}

#[tokio::test]
async fn the_recipient_argument_wins_over_the_message_override() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_message("+905550000001", WhatsappMessage::create("Hi").to("+905550000002"))
        .await
        .unwrap();

    assert_eq!(received_body(&server).await["to"], "+905550000001");
}

#[tokio::test]
async fn sends_a_template_message_through_the_message_builder() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    let message = WhatsappMessage::new().template(
        "order_shipped",
        "tr",
        vec![json!({ "type": "body", "parameters": [{ "type": "text", "text": "#1234" }] })],
    );

    bot(&server).send_message("+905551234567", message).await.unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["type"], "template");
    assert_eq!(body["template"]["name"], "order_shipped");
    assert_eq!(body["template"]["language"]["code"], "tr");
    assert_eq!(body["template"]["components"][0]["parameters"][0]["text"], "#1234");
}

#[tokio::test]
async fn send_template_builds_the_template_payload() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_template("+905551234567", "hello_world", "en_US", vec![])
        .await
        .unwrap();

    assert_eq!(
        received_body(&server).await,
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": "+905551234567",
            "type": "template",
            "template": { "name": "hello_world", "language": { "code": "en_US" } },
        })
    );
}

#[tokio::test]
async fn send_image_with_and_without_caption() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_image("+905551234567", "https://example.com/photo.jpg", Some("Look"))
        .await
        .unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["type"], "image");
    assert_eq!(
        body["image"],
        json!({ "link": "https://example.com/photo.jpg", "caption": "Look" })
    );

    let other = MockServer::start().await;
    mount_messages(&other).await;

    bot(&other)
        .send_image("+905551234567", "https://example.com/photo.jpg", Some(""))
        .await
        .unwrap();

    assert_eq!(
        received_body(&other).await["image"],
        json!({ "link": "https://example.com/photo.jpg" })
    );
}

#[tokio::test]
async fn send_document_with_caption_and_filename() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_document(
            "+905551234567",
            "https://example.com/report.pdf",
            Some("Monthly Report"),
            Some("monthly-report.pdf"),
        )
        .await
        .unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["type"], "document");
    assert_eq!(
        body["document"],
        json!({
            "link": "https://example.com/report.pdf",
            "caption": "Monthly Report",
            "filename": "monthly-report.pdf",
        })
    );
}

#[tokio::test]
async fn send_audio_has_no_caption() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_audio("+905551234567", "https://example.com/voice.mp3")
        .await
        .unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["type"], "audio");
    assert_eq!(body["audio"], json!({ "link": "https://example.com/voice.mp3" }));
}

#[tokio::test]
async fn send_video_with_caption() {
    let server = MockServer::start().await;
    mount_messages(&server).await;

    bot(&server)
        .send_video("+905551234567", "https://example.com/video.mp4", Some("Demo"))
        .await
        .unwrap();

    let body = received_body(&server).await;

    assert_eq!(body["type"], "video");
    assert_eq!(
        body["video"],
        json!({ "link": "https://example.com/video.mp4", "caption": "Demo" })
    );
}

#[tokio::test]
async fn a_meta_error_becomes_a_typed_api_error() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {
                "message": "(#131047) Re-engagement message",
                "type": "OAuthException",
                "code": 131_047,
                "error_subcode": 2_494_010,
            },
        })))
        .mount(&server)
        .await;

    let error = bot(&server).send_message("+905551234567", "Hi").await.unwrap_err();

    let Error::Api(error) = error else {
        panic!("expected an API error");
    };

    assert!(error.is_outside_message_window());
    assert_eq!(error.sub_code(), Some(2_494_010));
    assert_eq!(error.http_status(), Some(400));
    assert_eq!(error.description(), "(#131047) Re-engagement message");
}

#[tokio::test]
async fn an_expired_token_is_recognised() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(meta_error(
            401,
            190,
            "Error validating access token: Session has expired",
        ))
        .mount(&server)
        .await;

    let error = bot(&server).send_message("+1", "Hi").await.unwrap_err();

    assert!(matches!(error, Error::Api(ref api) if api.is_invalid_token()));
}

#[tokio::test]
async fn a_non_json_error_body_still_yields_an_api_error() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>Bad gateway</html>"))
        .mount(&server)
        .await;

    let error = bot(&server).send_message("+1", "Hi").await.unwrap_err();

    assert!(
        matches!(error, Error::Api(ref api) if api.code() == 502 && api.description() == "Unknown WhatsApp API error")
    );
}

#[tokio::test]
async fn an_error_object_inside_a_200_answer_is_an_error() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "error": { "message": "odd", "code": 100 } })))
        .mount(&server)
        .await;

    let error = bot(&server).send_message("+1", "Hi").await.unwrap_err();

    assert_eq!(error.whatsapp_error_code(), Some(100));
}

#[tokio::test]
async fn rate_limited_requests_are_retried() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(meta_error(429, 130_429, "Rate limit hit"))
        .up_to_n_times(2)
        .expect(2)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(accepted())
        .expect(1)
        .mount(&server)
        .await;

    let bot = WhatsappBot::new(config(&server).retry(3, Duration::ZERO)).unwrap();

    let answer = bot.send_message("+1", "Hi").await.unwrap();

    assert_eq!(answer["messages"][0]["id"], "wamid.abc123");
}

#[tokio::test]
async fn retries_stop_after_the_configured_count() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(meta_error(429, 130_429, "Rate limit hit"))
        .expect(3)
        .mount(&server)
        .await;

    let bot = WhatsappBot::new(config(&server).retry(2, Duration::ZERO)).unwrap();
    let error = bot.send_message("+1", "Hi").await.unwrap_err();

    assert!(matches!(error, Error::Api(ref api) if api.is_rate_limit()));
}

#[tokio::test]
async fn other_errors_are_not_retried() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(meta_error(400, 131_009, "Parameter value is not valid"))
        .expect(1)
        .mount(&server)
        .await;

    let bot = WhatsappBot::new(config(&server).retry(3, Duration::ZERO)).unwrap();

    assert!(bot.send_message("+1", "Hi").await.is_err());
}

#[tokio::test]
async fn raw_get_requests_send_the_payload_as_query_string() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/v27.0/1234567890/message_templates"))
        .and(query_param("limit", "5"))
        .and(query_param("name", "hello world"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": [] })))
        .expect(1)
        .mount(&server)
        .await;

    let answer = bot(&server)
        .request(
            "get",
            &format!("{}/v27.0/1234567890/message_templates", server.uri()),
            json!({ "limit": 5, "name": "hello world" }),
        )
        .await
        .unwrap();

    assert_eq!(answer, json!({ "data": [] }));
}

#[tokio::test]
async fn raw_requests_need_a_token() {
    let server = MockServer::start().await;
    let mut settings = config(&server);
    settings.access_token = String::new();

    let error = WhatsappBot::new(settings)
        .unwrap()
        .request("POST", &server.uri(), json!({}))
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingToken)));
}

#[tokio::test]
async fn transport_errors_do_not_leak_the_token() {
    let mut settings = BotConfig::new(PHONE_ID, TOKEN).api_url("http://127.0.0.1:1/v27.0");
    settings.retry_times = 0;

    let error = WhatsappBot::new(settings)
        .unwrap()
        .send_message("+1", "Hi")
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Http(_)));
    assert!(!format!("{error:?} {error}").contains(TOKEN));
}

#[test]
fn recipient_resolution_order() {
    let settings = BotConfig::new(PHONE_ID, TOKEN).to("+905550000000");
    let bot = WhatsappBot::new(settings).unwrap();
    let with_override = WhatsappMessage::create("Hi").to("+905559999999");
    let plain = WhatsappMessage::create("Hi");

    assert_eq!(
        bot.resolve_recipient(Some("+905551234567"), &with_override).unwrap(),
        "+905559999999"
    );
    assert_eq!(
        bot.resolve_recipient(Some("+905551234567"), &plain).unwrap(),
        "+905551234567"
    );
    assert_eq!(bot.resolve_recipient(Some(""), &plain).unwrap(), "+905550000000");
    assert_eq!(bot.resolve_recipient(None, &plain).unwrap(), "+905550000000");

    let unconfigured = WhatsappBot::new(BotConfig::new(PHONE_ID, TOKEN)).unwrap();

    assert!(matches!(
        unconfigured.resolve_recipient(None, &plain),
        Err(Error::Channel(ChannelError::MissingRecipient))
    ));
}

#[test]
fn localized_messages_are_available() {
    use laravel_whatsapp::messages;

    assert!(messages::MISSING_TOKEN.contains("WHATSAPP_ACCESS_TOKEN"));
    assert!(messages::tr::MISSING_TOKEN.contains("WHATSAPP_ACCESS_TOKEN"));
    assert!(messages::tr::API_ERROR.contains(":code"));
}

#[tokio::test]
async fn mark_as_read_posts_the_read_status_with_the_bearer_token() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(format!("/v27.0/{PHONE_ID}/messages")))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "success": true })))
        .expect(1)
        .mount(&server)
        .await;

    let answer = bot(&server)
        .mark_as_read("  wamid.HBgLMTYzMTU1NTExODE  ")
        .await
        .unwrap();

    assert_eq!(answer, json!({ "success": true }));
    assert_eq!(
        received_body(&server).await,
        json!({
            "messaging_product": "whatsapp",
            "status": "read",
            "message_id": "wamid.HBgLMTYzMTU1NTExODE",
        })
    );
}

#[tokio::test]
async fn mark_as_read_with_a_blank_id_is_a_config_error_without_calling_meta() {
    let server = MockServer::start().await;

    for id in ["", "   ", "\n"] {
        let error = bot(&server).mark_as_read(id).await.unwrap_err();

        assert!(matches!(error, Error::Config(_)), "{id:?}: {error:?}");
        assert!(error.to_string().contains("message id"));
    }

    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn mark_as_read_without_a_token_is_a_channel_error_without_calling_meta() {
    let server = MockServer::start().await;
    let mut settings = config(&server);
    settings.access_token = String::new();

    let error = WhatsappBot::new(settings)
        .unwrap()
        .mark_as_read("wamid.abc")
        .await
        .unwrap_err();

    assert!(matches!(error, Error::Channel(ChannelError::MissingToken)));
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn mark_as_read_surfaces_a_meta_error() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(format!("/v27.0/{PHONE_ID}/messages")))
        .respond_with(meta_error(400, 100, "Invalid parameter"))
        .mount(&server)
        .await;

    let error = bot(&server).mark_as_read("wamid.abc").await.unwrap_err();

    assert!(matches!(error, Error::Api(ref api) if api.code() == 100), "{error:?}");
}
