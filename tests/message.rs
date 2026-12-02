//! Port of the PHP `WhatsappMessageTest`.

use laravel_whatsapp::WhatsappMessage;
use serde_json::{Value, json};

#[test]
fn create_with_text() {
    let message = WhatsappMessage::create("Hello WhatsApp!");

    assert_eq!(message.get_text(), Some("Hello WhatsApp!"));
}

#[test]
fn create_empty_then_set_text() {
    let message = WhatsappMessage::new().text("Set later");

    assert_eq!(message.get_text(), Some("Set later"));
    assert_eq!(WhatsappMessage::create("").get_text(), None);
}

#[test]
fn content_is_alias_for_text() {
    let message = WhatsappMessage::new().content("Via content()");

    assert_eq!(message.get_text(), Some("Via content()"));
}

#[test]
fn to_array_text_payload() {
    let payload = WhatsappMessage::create("Hello").to_array();

    assert_eq!(payload["messaging_product"], "whatsapp");
    assert_eq!(payload["recipient_type"], "individual");
    assert_eq!(payload["type"], "text");
    assert_eq!(payload["text"]["body"], "Hello");
    assert!(payload.get("to").is_none());
}

#[test]
fn preview_enabled_by_default() {
    let payload = WhatsappMessage::create("Hello").to_array();

    assert_eq!(payload["text"]["preview_url"], true);
}

#[test]
fn preview_can_be_disabled() {
    let payload = WhatsappMessage::create("Hello").preview(false).to_array();

    assert_eq!(payload["text"]["preview_url"], false);
}

#[test]
fn to_sets_recipient_in_payload() {
    let message = WhatsappMessage::create("Hello").to("+905551234567");

    assert_eq!(message.to_array()["to"], "+905551234567");
    assert_eq!(message.get_to(), Some("+905551234567"));
}

#[test]
fn get_to_returns_none_when_not_set() {
    assert_eq!(WhatsappMessage::create("Hello").get_to(), None);
}

#[test]
fn is_template_false_by_default() {
    assert!(!WhatsappMessage::create("Hello").is_template());
}

#[test]
fn template_mode_switches_type() {
    let message = WhatsappMessage::new().template("hello_world", "en", vec![]);
    let payload = message.to_array();

    assert!(message.is_template());
    assert_eq!(payload["type"], "template");
    assert_eq!(payload["template"]["name"], "hello_world");
    assert_eq!(payload["template"]["language"]["code"], "en");
    assert!(payload.get("text").is_none());
}

#[test]
fn template_with_language() {
    let payload = WhatsappMessage::new()
        .template("order_shipped", "tr", vec![])
        .to_array();

    assert_eq!(payload["template"]["language"]["code"], "tr");
}

#[test]
fn template_with_components() {
    let components = vec![json!({
        "type": "body",
        "parameters": [{ "type": "text", "text": "#1234" }],
    })];

    let payload = WhatsappMessage::new()
        .template("order_shipped", "en", components)
        .to_array();

    assert_eq!(payload["template"]["components"].as_array().map(Vec::len), Some(1));
    assert_eq!(payload["template"]["components"][0]["type"], "body");
    assert_eq!(payload["template"]["components"][0]["parameters"][0]["text"], "#1234");
}

#[test]
fn template_without_components_omits_key() {
    let payload = WhatsappMessage::new().template("hello_world", "en", vec![]).to_array();

    assert!(payload["template"].get("components").is_none());
}

#[test]
fn text_after_template_reverts_to_text_mode() {
    let message = WhatsappMessage::new()
        .template("hello_world", "en", vec![])
        .text("Back to text");

    assert!(!message.is_template());
    assert_eq!(message.to_array()["type"], "text");
}

#[test]
fn recipient_survives_template_mode() {
    let payload: Value = WhatsappMessage::new()
        .to("+905551234567")
        .template("hello_world", "en", vec![])
        .to_array();

    assert_eq!(payload["to"], "+905551234567");
}

#[test]
fn a_plain_string_converts_to_a_message_without_preview() {
    let message = WhatsappMessage::from("Hi");

    assert_eq!(message.get_text(), Some("Hi"));
    assert!(!message.get_preview());
}
