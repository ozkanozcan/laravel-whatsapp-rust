//! Webhooks without a framework: the handshake, the signature, `WebhookConfig::receive` and the typed
//! notifications, driven by the realistic Cloud API payloads in `fixtures/webhooks/`.

use hmac::{Hmac, KeyInit, Mac};
use laravel_whatsapp::webhook::{
    DEFAULT_MAX_WEBHOOK_BYTES, SIGNATURE_HEADER, STATUS_DELIVERED, STATUS_FAILED, STATUS_READ, STATUS_SENT,
};
use laravel_whatsapp::{Webhook, WebhookConfig, WebhookError, parse_webhook, verify_challenge, verify_signature};
use sha2::Sha256;

const VERIFY_TOKEN: &str = "my-verify-token";
const APP_SECRET: &str = "my-app-secret";

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../fixtures/webhooks/", $name, ".json"))
    };
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sign(body: &[u8], secret: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);

    format!("sha256={}", hex(&mac.finalize().into_bytes()))
}

fn parse(body: &str) -> Webhook {
    parse_webhook(body.as_bytes()).expect("the fixture should parse")
}

fn query(mode: &str, token: &str, challenge: &str) -> String {
    format!("hub.mode={mode}&hub.verify_token={token}&hub.challenge={challenge}")
}

// verify_challenge

#[test]
fn the_handshake_returns_the_challenge() {
    let result = verify_challenge(&query("subscribe", VERIFY_TOKEN, "1158201444"), VERIFY_TOKEN);

    assert_eq!(result.as_deref(), Ok("1158201444"));
}

#[test]
fn the_handshake_accepts_a_leading_question_mark() {
    let raw = format!("?{}", query("subscribe", VERIFY_TOKEN, "42"));

    assert_eq!(verify_challenge(&raw, VERIFY_TOKEN).as_deref(), Ok("42"));
}

#[test]
fn the_handshake_decodes_url_encoded_values() {
    let raw = "hub.mode=subscribe&hub.verify_token=my%20token%2Bx&hub.challenge=a%20b%26c";

    assert_eq!(verify_challenge(raw, "my token+x").as_deref(), Ok("a b&c"));
}

#[test]
fn a_wrong_verify_token_is_forbidden() {
    let error = verify_challenge(&query("subscribe", "nope", "1"), VERIFY_TOKEN).unwrap_err();

    assert_eq!(error, WebhookError::InvalidVerifyToken);
    assert_eq!(error.status(), 403);
}

#[test]
fn a_token_that_is_a_prefix_or_extension_of_the_real_one_is_forbidden() {
    for token in ["my-verify", "my-verify-token-x", ""] {
        let error = verify_challenge(&query("subscribe", token, "1"), VERIFY_TOKEN).unwrap_err();

        assert_eq!(error, WebhookError::InvalidVerifyToken, "{token:?}");
    }
}

#[test]
fn a_missing_query_token_is_forbidden() {
    let error = verify_challenge("hub.mode=subscribe&hub.challenge=1", VERIFY_TOKEN).unwrap_err();

    assert_eq!(error, WebhookError::InvalidVerifyToken);
}

#[test]
fn an_empty_configured_token_is_a_server_error_even_when_the_query_token_is_empty() {
    for raw in [
        query("subscribe", "", "1"),
        query("subscribe", "anything", "1"),
        String::new(),
    ] {
        let error = verify_challenge(&raw, "").unwrap_err();

        assert_eq!(error, WebhookError::MissingVerifyToken, "{raw}");
        assert_eq!(error.status(), 500);
    }
}

#[test]
fn a_mode_other_than_subscribe_is_a_bad_request() {
    for raw in [
        query("unsubscribe", VERIFY_TOKEN, "1"),
        format!("hub.verify_token={VERIFY_TOKEN}&hub.challenge=1"),
    ] {
        let error = verify_challenge(&raw, VERIFY_TOKEN).unwrap_err();

        assert!(matches!(error, WebhookError::InvalidVerifyRequest(_)), "{raw}");
        assert_eq!(error.status(), 400);
    }
}

#[test]
fn a_missing_or_empty_challenge_is_a_bad_request() {
    for raw in [
        format!("hub.mode=subscribe&hub.verify_token={VERIFY_TOKEN}"),
        query("subscribe", VERIFY_TOKEN, ""),
    ] {
        let error = verify_challenge(&raw, VERIFY_TOKEN).unwrap_err();

        assert!(matches!(error, WebhookError::InvalidVerifyRequest(_)), "{raw}");
        assert_eq!(error.status(), 400);
    }
}

#[test]
fn the_config_verifies_with_its_own_token() {
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET);

    assert_eq!(
        config
            .verify_challenge(&query("subscribe", VERIFY_TOKEN, "7"))
            .as_deref(),
        Ok("7")
    );
    assert_eq!(
        config.verify_challenge(&query("subscribe", "x", "7")),
        Err(WebhookError::InvalidVerifyToken)
    );
}

// verify_signature

#[test]
fn a_known_vector_verifies() {
    // printf '%s' hello | openssl dgst -sha256 -hmac secret
    let header = "sha256=88aab3ede8d3adf94d26ab90d3bafd4a2083070c3bcce9c014ee04a443847c0b";

    assert_eq!(verify_signature(b"hello", header, "secret"), Ok(()));
    assert_eq!(sign(b"hello", "secret"), header);
    assert!(verify_signature(b"hellO", header, "secret").is_err());
}

#[test]
fn a_valid_signature_verifies() {
    let body = fixture!("text").as_bytes();

    assert_eq!(verify_signature(body, &sign(body, APP_SECRET), APP_SECRET), Ok(()));
}

#[test]
fn uppercase_hex_and_surrounding_space_are_accepted() {
    let body = fixture!("text").as_bytes();
    let signature = sign(body, APP_SECRET);
    let upper = format!("sha256={}", signature.trim_start_matches("sha256=").to_uppercase());

    assert_eq!(verify_signature(body, &upper, APP_SECRET), Ok(()));
    assert_eq!(verify_signature(body, &format!("  {signature} "), APP_SECRET), Ok(()));
}

#[test]
fn a_wrong_secret_or_a_changed_body_is_unauthorized() {
    let body = fixture!("text").as_bytes();
    let signature = sign(body, APP_SECRET);
    let mut changed = body.to_vec();
    *changed.last_mut().unwrap() ^= 1;

    for error in [
        verify_signature(body, &signature, "other-secret").unwrap_err(),
        verify_signature(&changed, &signature, APP_SECRET).unwrap_err(),
        verify_signature(&body[..body.len() - 1], &signature, APP_SECRET).unwrap_err(),
        verify_signature(b"", &signature, APP_SECRET).unwrap_err(),
    ] {
        assert!(matches!(error, WebhookError::InvalidSignature(_)), "{error:?}");
        assert_eq!(error.status(), 401);
    }
}

#[test]
fn a_missing_or_malformed_header_is_unauthorized() {
    let body = fixture!("text").as_bytes();
    let signature = sign(body, APP_SECRET);
    let digest = signature.trim_start_matches("sha256=");

    for header in [
        String::new(),
        "   ".to_owned(),
        digest.to_owned(),
        format!("sha1={digest}"),
        "sha256=".to_owned(),
        "sha256=zzzz".to_owned(),
        format!("sha256={}", &digest[..digest.len() - 1]),
        format!("sha256={digest}00"),
        format!("sha256={}g", &digest[..digest.len() - 1]),
    ] {
        let error = verify_signature(body, &header, APP_SECRET).unwrap_err();

        assert!(matches!(error, WebhookError::InvalidSignature(_)), "{header:?}");
        assert_eq!(error.status(), 401);
    }
}

#[test]
fn an_empty_app_secret_is_a_server_error_even_with_a_matching_signature() {
    let body = fixture!("text").as_bytes();
    let error = verify_signature(body, &sign(body, ""), "").unwrap_err();

    assert_eq!(error, WebhookError::MissingAppSecret);
    assert_eq!(error.status(), 500);
    assert_eq!(
        verify_signature(body, "", "").unwrap_err(),
        WebhookError::MissingAppSecret
    );
}

// WebhookConfig

#[test]
fn receive_decodes_a_signed_notification() {
    let body = fixture!("text").as_bytes();
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET);
    let webhook = config.receive(body, &sign(body, APP_SECRET)).unwrap();

    assert_eq!(webhook, parse(fixture!("text")));
    assert_eq!(webhook.messages().len(), 1);
}

#[test]
fn receive_refuses_a_bad_signature() {
    let body = fixture!("text").as_bytes();
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET);

    assert!(matches!(
        config.receive(body, &sign(body, "other")),
        Err(WebhookError::InvalidSignature(_))
    ));
    assert!(matches!(
        config.receive(body, ""),
        Err(WebhookError::InvalidSignature(_))
    ));
}

#[test]
fn receive_checks_the_size_before_the_signature() {
    let body = fixture!("text").as_bytes();
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET).max_body_bytes(body.len() - 1);

    // Even a correct signature, an absent one or a missing secret: the size answer comes first.
    for (config, signature) in [
        (config.clone(), sign(body, APP_SECRET)),
        (config.clone(), String::new()),
        (
            WebhookConfig::new(VERIFY_TOKEN, "").max_body_bytes(body.len() - 1),
            String::new(),
        ),
    ] {
        let error = config.receive(body, &signature).unwrap_err();

        assert_eq!(error, WebhookError::PayloadTooLarge(body.len() - 1));
        assert_eq!(error.status(), 413);
    }
}

#[test]
fn a_body_of_exactly_the_limit_is_accepted() {
    let body = fixture!("text").as_bytes();
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET).max_body_bytes(body.len());

    assert!(config.receive(body, &sign(body, APP_SECRET)).is_ok());
}

#[test]
fn a_signed_body_that_is_not_json_is_a_bad_request() {
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET);

    for body in ["not json", "", "[1, 2]", "{\"entry\": 3}"] {
        let error = config
            .receive(body.as_bytes(), &sign(body.as_bytes(), APP_SECRET))
            .unwrap_err();

        assert!(matches!(error, WebhookError::InvalidPayload(_)), "{body:?}");
        assert_eq!(error.status(), 400);
    }
}

#[test]
fn an_unsigned_invalid_body_is_unauthorized_not_a_bad_request() {
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET);
    let error = config.receive(b"not json", "").unwrap_err();

    assert!(matches!(error, WebhookError::InvalidSignature(_)));
}

#[test]
fn the_config_defaults_and_hides_its_secrets_in_debug() {
    let config = WebhookConfig::new(VERIFY_TOKEN, APP_SECRET);

    assert_eq!(WebhookConfig::default().max_body_bytes, DEFAULT_MAX_WEBHOOK_BYTES);
    assert_eq!(config.max_body_bytes, 4 << 20);

    let debug = format!("{config:?}");

    assert!(!debug.contains(VERIFY_TOKEN), "{debug}");
    assert!(!debug.contains(APP_SECRET), "{debug}");
    assert!(debug.contains("<redacted>"), "{debug}");
    assert!(format!("{:?}", WebhookConfig::default()).contains("<unset>"));
}

#[test]
fn webhook_errors_have_readable_messages() {
    assert!(
        WebhookError::MissingVerifyToken
            .to_string()
            .contains("WHATSAPP_VERIFY_TOKEN")
    );
    assert!(
        WebhookError::MissingAppSecret
            .to_string()
            .contains("WHATSAPP_APP_SECRET")
    );
    assert!(WebhookError::PayloadTooLarge(100).to_string().contains("100"));
    assert_eq!(SIGNATURE_HEADER, "X-Hub-Signature-256");
}

// Parsing

#[test]
fn a_text_message_carries_the_contact_and_the_phone_number() {
    let webhook = parse(fixture!("text"));

    assert_eq!(webhook.object, "whatsapp_business_account");
    assert_eq!(webhook.entry[0].id, "102290129340398");
    assert_eq!(webhook.entry[0].changes[0].field, "messages");
    assert_eq!(webhook.entry[0].changes[0].value.messaging_product, "whatsapp");
    assert!(webhook.statuses().is_empty());

    let messages = webhook.messages();

    assert_eq!(messages.len(), 1);

    let inbound = &messages[0];
    let message = &inbound.message;

    assert_eq!(inbound.phone_number_id, "106540352242922");
    assert_eq!(inbound.display_phone_number, "15550783881");
    assert_eq!(inbound.contact_name.as_deref(), Some("Sheena Nelson"));
    assert_eq!(message.kind, "text");
    assert_eq!(message.from, "16315551181");
    assert!(message.id.starts_with("wamid.HBgL"));
    assert_eq!(message.text.as_ref().unwrap().body, "this is a text message");
    assert_eq!(message.content(), "this is a text message");
    assert_eq!(message.unix_timestamp(), Some(1_504_902_988));
    assert!(message.media().is_none());
    assert!(message.context.is_none());
}

#[test]
fn an_image_has_media_and_a_caption() {
    let message = parse(fixture!("image")).messages().remove(0).message;
    let image = message.image.as_ref().unwrap();

    assert_eq!(message.kind, "image");
    assert_eq!(image.id, "1003383421387256");
    assert_eq!(image.mime_type, "image/jpeg");
    assert_eq!(image.caption, "Look at this");
    assert!(!image.sha256.is_empty());
    assert_eq!(message.content(), "Look at this");
    assert_eq!(message.media(), Some(image));
}

#[test]
fn a_document_has_a_filename() {
    let message = parse(fixture!("document")).messages().remove(0).message;
    let document = message.document.as_ref().unwrap();

    assert_eq!(document.filename, "invoice.pdf");
    assert_eq!(document.mime_type, "application/pdf");
    assert_eq!(document.id, "doc-media-1");
    assert_eq!(message.content(), "Invoice");
    assert_eq!(message.media(), Some(document));
}

#[test]
fn a_voice_note_is_audio_without_content() {
    let message = parse(fixture!("audio")).messages().remove(0).message;
    let audio = message.audio.as_ref().unwrap();

    assert!(audio.voice);
    assert_eq!(audio.id, "aud-media-1");
    assert_eq!(audio.mime_type, "audio/ogg; codecs=opus");
    assert_eq!(message.content(), "");
    assert_eq!(message.media(), Some(audio));
}

#[test]
fn a_video_has_media_and_a_caption() {
    let message = parse(fixture!("video")).messages().remove(0).message;
    let video = message.video.as_ref().unwrap();

    assert_eq!(video.id, "vid-media-1");
    assert_eq!(video.mime_type, "video/mp4");
    assert_eq!(message.content(), "Clip");
    assert_eq!(message.media(), Some(video));
}

#[test]
fn a_sticker_has_media_and_no_content() {
    let message = parse(fixture!("sticker")).messages().remove(0).message;
    let sticker = message.sticker.as_ref().unwrap();

    assert_eq!(sticker.mime_type, "image/webp");
    assert!(!sticker.animated);
    assert_eq!(message.content(), "");
    assert_eq!(message.media(), Some(sticker));
}

#[test]
fn a_location_has_coordinates() {
    let message = parse(fixture!("location")).messages().remove(0).message;
    let location = message.location.as_ref().unwrap();

    assert!((location.latitude - 41.0082).abs() < f64::EPSILON);
    assert!((location.longitude - 28.9784).abs() < f64::EPSILON);
    assert_eq!(location.name, "Istanbul");
    assert_eq!(location.address, "Fatih");
    assert_eq!(message.content(), "");
    assert!(message.media().is_none());
}

#[test]
fn a_template_quick_reply_is_a_button_with_context() {
    let message = parse(fixture!("button")).messages().remove(0).message;
    let button = message.button.as_ref().unwrap();
    let context = message.context.as_ref().unwrap();

    assert_eq!(message.kind, "button");
    assert_eq!(button.payload, "Yes-Button-Payload");
    assert_eq!(button.text, "Yes");
    assert_eq!(message.content(), "Yes");
    assert_eq!(context.id, "wamid.orig");
    assert_eq!(context.from, "15550783881");
    assert!(!context.forwarded);
}

#[test]
fn an_interactive_button_reply_has_a_title() {
    let message = parse(fixture!("interactive_button_reply")).messages().remove(0).message;
    let interactive = message.interactive.as_ref().unwrap();
    let reply = interactive.button_reply.as_ref().unwrap();

    assert_eq!(interactive.kind, "button_reply");
    assert!(interactive.list_reply.is_none());
    assert_eq!(reply.id, "btn-1");
    assert_eq!(reply.title, "Approve");
    assert_eq!(message.content(), "Approve");
}

#[test]
fn an_interactive_list_reply_has_a_title_and_a_description() {
    let message = parse(fixture!("interactive_list_reply")).messages().remove(0).message;
    let interactive = message.interactive.as_ref().unwrap();
    let reply = interactive.list_reply.as_ref().unwrap();

    assert_eq!(interactive.kind, "list_reply");
    assert!(interactive.button_reply.is_none());
    assert_eq!(reply.id, "row-2");
    assert_eq!(reply.title, "Express");
    assert_eq!(reply.description, "1-2 days");
    assert_eq!(message.content(), "Express");
}

#[test]
fn a_reaction_names_the_message_it_reacts_to() {
    let message = parse(fixture!("reaction")).messages().remove(0).message;
    let reaction = message.reaction.as_ref().unwrap();

    assert_eq!(reaction.message_id, "wamid.orig");
    assert_eq!(reaction.emoji, "\u{1F44D}");
    assert_eq!(message.content(), "");
}

#[test]
fn a_reply_carries_its_context() {
    let message = parse(fixture!("reply_context")).messages().remove(0).message;
    let context = message.context.as_ref().unwrap();

    assert_eq!(message.content(), "Yes, please");
    assert_eq!(context.id, "wamid.orig");
    assert!(context.forwarded);
    assert!(context.frequently_forwarded);
}

#[test]
fn an_unsupported_message_carries_its_errors() {
    let message = parse(fixture!("unsupported")).messages().remove(0).message;

    assert_eq!(message.kind, "unsupported");
    assert_eq!(message.content(), "");
    assert_eq!(message.errors.len(), 1);
    assert_eq!(message.errors[0].code, 131_051);
    assert_eq!(message.errors[0].error_data.details, "Unsupported message type");

    let error = message.errors[0].api_error();

    assert_eq!(error.code(), 131_051);
    assert_eq!(error.description(), "Message type is not currently supported");
}

#[test]
fn a_sent_status_has_a_billable_conversation() {
    let webhook = parse(fixture!("status_sent"));
    let updates = webhook.statuses();

    assert!(webhook.messages().is_empty());
    assert_eq!(updates.len(), 1);

    let update = &updates[0];
    let status = &update.status;
    let conversation = status.conversation.as_ref().unwrap();
    let pricing = status.pricing.as_ref().unwrap();

    assert_eq!(update.phone_number_id, "106540352242922");
    assert_eq!(update.display_phone_number, "15550783881");
    assert_eq!(status.id, "wamid.sent1");
    assert_eq!(status.status, STATUS_SENT);
    assert_eq!(status.recipient_id, "16315551181");
    assert_eq!(status.unix_timestamp(), Some(1_504_902_988));
    assert_eq!(conversation.id, "conv-1");
    assert_eq!(conversation.expiration_timestamp, "1504989388");
    assert_eq!(conversation.origin.kind, "service");
    assert!(pricing.billable);
    assert_eq!(pricing.pricing_model, "CBP");
    assert_eq!(pricing.category, "service");
    assert_eq!(pricing.kind, "");
    assert!(update.error().is_none());
}

#[test]
fn a_delivered_status_can_be_free() {
    let update = parse(fixture!("status_delivered")).statuses().remove(0);
    let pricing = update.status.pricing.as_ref().unwrap();

    assert_eq!(update.status.status, STATUS_DELIVERED);
    assert!(!pricing.billable);
    assert_eq!(pricing.kind, "free_customer_service");
    assert_eq!(update.status.conversation.as_ref().unwrap().expiration_timestamp, "");
    assert!(update.error().is_none());
}

#[test]
fn a_read_status_parses() {
    let update = parse(fixture!("status_read")).statuses().remove(0);

    assert_eq!(update.status.status, STATUS_READ);
    assert_eq!(update.status.unix_timestamp(), Some(1_504_902_995));
    assert_eq!(update.status.id, "wamid.read1");
}

#[test]
fn a_failed_status_outside_the_window_has_an_api_error() {
    let update = parse(fixture!("status_failed")).statuses().remove(0);
    let error = update.error().unwrap();

    assert_eq!(update.status.status, STATUS_FAILED);
    assert!(update.status.conversation.is_none());
    assert!(update.status.pricing.is_none());
    assert_eq!(error.code(), 131_047);
    assert_eq!(error.description(), "Re-engagement message");
    assert!(error.is_outside_message_window());
    assert!(!error.is_phone_number_not_on_whatsapp());
    assert!(!error.is_rate_limit());
    assert!(
        update.status.errors[0]
            .href
            .starts_with("https://developers.facebook.com/")
    );
    assert!(update.status.errors[0].error_data.details.contains("24 hours"));
}

#[test]
fn an_undeliverable_status_falls_back_to_the_details_for_its_description() {
    let update = parse(fixture!("status_failed_131026")).statuses().remove(0);
    let error = update.error().unwrap();

    assert_eq!(error.code(), 131_026);
    assert_eq!(error.description(), "Message undeliverable");
    assert!(error.is_phone_number_not_on_whatsapp());
    assert!(!error.is_outside_message_window());
}

#[test]
fn the_error_description_prefers_message_then_details_then_title() {
    let error = |json: &str| {
        serde_json::from_str::<laravel_whatsapp::webhook::NotificationError>(json)
            .unwrap()
            .api_error()
    };

    assert_eq!(
        error(r#"{"code":1,"title":"T","message":"M","error_data":{"details":"D"}}"#).description(),
        "M"
    );
    assert_eq!(
        error(r#"{"code":1,"title":"T","error_data":{"details":"D"}}"#).description(),
        "D"
    );
    assert_eq!(error(r#"{"code":1,"title":"T"}"#).description(), "T");
    assert_eq!(error(r#"{"code":1}"#).description(), "");
}

#[test]
fn a_mixed_notification_is_flattened_in_order_with_the_right_context() {
    let webhook = parse(fixture!("mixed"));

    assert_eq!(webhook.entry.len(), 2);

    let messages = webhook.messages();
    let ids: Vec<_> = messages.iter().map(|inbound| inbound.message.id.as_str()).collect();

    assert_eq!(ids, ["wamid.mix1", "wamid.mix2", "wamid.mix3"]);

    // The first sender has a contact, the second has none in its change, the third is on another number.
    assert_eq!(messages[0].contact_name.as_deref(), Some("Sheena Nelson"));
    assert_eq!(messages[0].phone_number_id, "106540352242922");
    assert_eq!(messages[1].contact_name, None);
    assert_eq!(messages[1].phone_number_id, "106540352242922");
    assert_eq!(messages[2].contact_name.as_deref(), Some("Ada Lovelace"));
    assert_eq!(messages[2].phone_number_id, "209876543210987");
    assert_eq!(messages[2].display_phone_number, "15559876543");

    let statuses = webhook.statuses();
    let ids: Vec<_> = statuses.iter().map(|update| update.status.id.as_str()).collect();

    assert_eq!(ids, ["wamid.mixs1", "wamid.mixs2", "wamid.mixs3"]);
    assert_eq!(statuses[0].status.status, STATUS_DELIVERED);
    assert_eq!(statuses[1].status.status, STATUS_READ);
    assert_eq!(statuses[2].status.status, STATUS_SENT);
    assert_eq!(statuses[2].phone_number_id, "106540352242922");
}

#[test]
fn every_fixture_parses_and_keeps_its_content() {
    let all = [
        fixture!("text"),
        fixture!("image"),
        fixture!("document"),
        fixture!("audio"),
        fixture!("video"),
        fixture!("sticker"),
        fixture!("location"),
        fixture!("button"),
        fixture!("interactive_button_reply"),
        fixture!("interactive_list_reply"),
        fixture!("reaction"),
        fixture!("reply_context"),
        fixture!("unsupported"),
        fixture!("status_sent"),
        fixture!("status_delivered"),
        fixture!("status_read"),
        fixture!("status_failed"),
        fixture!("status_failed_131026"),
        fixture!("mixed"),
    ];

    for body in all {
        let webhook = parse(body);

        assert_eq!(webhook.object, "whatsapp_business_account", "{body}");
        assert!(
            !webhook.messages().is_empty() || !webhook.statuses().is_empty(),
            "{body}"
        );

        // Serializing and parsing again loses nothing.
        let again: Webhook = serde_json::from_str(&serde_json::to_string(&webhook).unwrap()).unwrap();

        assert_eq!(again, webhook, "{body}");
    }
}

#[test]
fn unknown_fields_are_ignored_and_optional_fields_may_be_missing() {
    let body = r#"{
        "object": "whatsapp_business_account",
        "something_new": {"a": 1},
        "entry": [{"id": "1", "extra": true, "changes": [{"field": "messages", "value": {
            "messages": [{"id": "wamid.x", "from": "1", "type": "text", "text": {"body": "hi", "preview": 1}, "brand_new": []}]
        }}]}]
    }"#;
    let webhook = parse(body);
    let inbound = webhook.messages().remove(0);

    assert_eq!(inbound.message.content(), "hi");
    assert_eq!(inbound.message.timestamp, "");
    assert_eq!(inbound.message.unix_timestamp(), None);
    assert_eq!(inbound.phone_number_id, "");
    assert_eq!(inbound.contact_name, None);
    assert!(webhook.statuses().is_empty());
}

#[test]
fn an_empty_object_is_an_empty_notification() {
    let webhook = parse("{}");

    assert!(webhook.entry.is_empty());
    assert!(webhook.messages().is_empty());
    assert!(webhook.statuses().is_empty());
}

#[test]
fn a_non_numeric_timestamp_is_none_and_an_empty_profile_name_is_no_name() {
    let body = r#"{"entry":[{"changes":[{"value":{
        "contacts": [{"wa_id": "1", "profile": {"name": ""}}],
        "messages": [{"id": "m", "from": "1", "timestamp": "soon", "type": "text", "text": {"body": "x"}}]
    }}]}]}"#;
    let inbound = parse(body).messages().remove(0);

    assert_eq!(inbound.message.unix_timestamp(), None);
    assert_eq!(inbound.contact_name, None);
}

#[test]
fn a_non_json_body_is_an_invalid_payload() {
    let error = parse_webhook(b"nope").unwrap_err();

    assert!(matches!(error, WebhookError::InvalidPayload(_)));
    assert_eq!(error.status(), 400);
}

#[test]
fn the_status_codes_match_the_documented_mapping() {
    assert_eq!(WebhookError::MissingVerifyToken.status(), 500);
    assert_eq!(WebhookError::MissingAppSecret.status(), 500);
    assert_eq!(WebhookError::InvalidVerifyToken.status(), 403);
    assert_eq!(WebhookError::InvalidVerifyRequest("x").status(), 400);
    assert_eq!(WebhookError::InvalidPayload("x".to_owned()).status(), 400);
    assert_eq!(WebhookError::InvalidSignature("x").status(), 401);
    assert_eq!(WebhookError::PayloadTooLarge(1).status(), 413);
}
