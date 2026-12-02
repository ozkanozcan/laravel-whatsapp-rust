//! The Laravel Rust webhook integration: the handshake and notification routes, the events and the
//! `VerifyWhatsappWebhook` middleware, driven by the payloads in `fixtures/webhooks/`.
#![cfg(feature = "laravel")]

use std::sync::atomic::{AtomicUsize, Ordering};

use hmac::{Hmac, KeyInit, Mac};
use laravel::event::{self, Event};
use laravel::foundation::ApplicationBuilder;
use laravel::http::Request;
use laravel::prelude::*;
use laravel::testing::prelude::*;
use laravel_whatsapp::{
    VerifyWhatsappWebhook, Webhook, WhatsappMessageReceived, WhatsappServiceProvider, WhatsappStatusUpdated,
    WhatsappWebhookConfig, WhatsappWebhookReceived, handle_webhook, verify_webhook_challenge,
};
use sha2::Sha256;

const VERIFY_TOKEN: &str = "laravel-verify-token";
const APP_SECRET: &str = "laravel-app-secret";
const SIGNATURE: &str = "x-hub-signature-256";

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../fixtures/webhooks/", $name, ".json"))
    };
}

fn sign(body: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(APP_SECRET.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    let hex: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    format!("sha256={hex}")
}

async fn custom(request: Request) -> laravel::Result<String> {
    let webhook = request.extension::<Webhook>().or_abort(500)?;
    let ids: Vec<_> = webhook
        .messages()
        .into_iter()
        .map(|inbound| inbound.message.id)
        .collect();

    Ok(format!("verified {}", ids.join(",")))
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(WhatsappServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.api(|route| {
                route.get("/whatsapp/webhook", verify_webhook_challenge);
                route.post("/whatsapp/webhook", handle_webhook);
                route.post("/whatsapp/custom", custom).middleware(VerifyWhatsappWebhook);
            });
        })
}

fn secrets() -> ApplicationBuilder {
    configure().with_envs([
        ("WHATSAPP_VERIFY_TOKEN", VERIFY_TOKEN),
        ("WHATSAPP_APP_SECRET", APP_SECRET),
    ])
}

fn app() -> Application {
    secrets().create()
}

fn handshake(token: &str, challenge: &str) -> String {
    format!("/api/whatsapp/webhook?hub.mode=subscribe&hub.verify_token={token}&hub.challenge={challenge}")
}

fn signed(app: &Application, uri: &str, body: &'static str) -> laravel::testing::TestRequest {
    app.post(uri)
        .header("content-type", "application/json")
        .header(SIGNATURE, sign(body))
        .body(body)
}

// The configuration section

#[laravel::test]
async fn the_config_section_reads_the_environment_and_hides_secrets() {
    let app = secrets().with_env("WHATSAPP_WEBHOOK_MAX_BYTES", "1234").create();
    let section = app.config().section::<WhatsappWebhookConfig>().clone();

    assert_eq!(section.verify_token, VERIFY_TOKEN);
    assert_eq!(section.app_secret, APP_SECRET);
    assert_eq!(section.max_body_bytes, 1234);

    let settings = section.webhook_config();

    assert_eq!(settings.verify_token, VERIFY_TOKEN);
    assert_eq!(settings.app_secret, APP_SECRET);
    assert_eq!(settings.max_body_bytes, 1234);

    for debug in [format!("{section:?}"), format!("{settings:?}")] {
        assert!(!debug.contains(VERIFY_TOKEN), "{debug}");
        assert!(!debug.contains(APP_SECRET), "{debug}");
    }
}

#[laravel::test]
async fn the_config_section_defaults_to_four_mebibytes_and_treats_zero_as_the_default() {
    let defaults = app().config().section::<WhatsappWebhookConfig>().clone();

    assert_eq!(defaults.max_body_bytes, 4 << 20);

    let zero = secrets().with_env("WHATSAPP_WEBHOOK_MAX_BYTES", "0").create();

    assert_eq!(
        zero.config()
            .section::<WhatsappWebhookConfig>()
            .webhook_config()
            .max_body_bytes,
        4 << 20
    );

    let unset = configure().create();
    let section = unset.config().section::<WhatsappWebhookConfig>().clone();

    assert_eq!(section.verify_token, "");
    assert_eq!(section.app_secret, "");
}

// GET handshake

#[laravel::test(app = app)]
async fn the_handshake_answers_the_challenge(app: Application) -> laravel::Result<()> {
    let response = app.get(handshake(VERIFY_TOKEN, "1158201444")).await;

    response.assert_ok();
    assert_eq!(response.text(), "1158201444");

    Ok(())
}

#[laravel::test(app = app)]
async fn the_handshake_decodes_the_query(app: Application) -> laravel::Result<()> {
    let response = app
        .get("/api/whatsapp/webhook?hub.mode=subscribe&hub.verify_token=laravel-verify-token&hub.challenge=a%20b")
        .await;

    response.assert_ok();
    assert_eq!(response.text(), "a b");

    Ok(())
}

#[laravel::test(app = app)]
async fn a_wrong_verify_token_is_forbidden(app: Application) -> laravel::Result<()> {
    let response = app.get(handshake("nope", "1158201444")).await;

    response.assert_status(403);
    assert!(!response.text().contains("1158201444"));

    Ok(())
}

#[laravel::test(app = app)]
async fn a_handshake_that_is_not_a_subscribe_request_is_a_bad_request(app: Application) -> laravel::Result<()> {
    app.get(format!(
        "/api/whatsapp/webhook?hub.mode=unsubscribe&hub.verify_token={VERIFY_TOKEN}&hub.challenge=1"
    ))
    .await
    .assert_status(400);
    app.get(format!(
        "/api/whatsapp/webhook?hub.mode=subscribe&hub.verify_token={VERIFY_TOKEN}"
    ))
    .await
    .assert_status(400);
    app.get("/api/whatsapp/webhook").await.assert_status(400);

    Ok(())
}

#[laravel::test]
async fn a_missing_verify_token_setting_is_a_server_error() {
    let app = configure().create();

    // Neither a matching empty token nor any other token gets through.
    app.get("/api/whatsapp/webhook?hub.mode=subscribe&hub.verify_token=&hub.challenge=1")
        .await
        .assert_status(500);
    app.get(handshake(VERIFY_TOKEN, "1")).await.assert_status(500);
}

// POST notifications

#[laravel::test(app = app)]
async fn a_signed_notification_answers_ok_and_dispatches_the_events(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        let events = event::fake();

        signed(&app, "/api/whatsapp/webhook", fixture!("mixed"))
            .await
            .assert_ok();

        events.assert_dispatched_times::<WhatsappWebhookReceived>(1);
        events.assert_dispatched_where::<WhatsappWebhookReceived>(|event| {
            event.webhook.entry.len() == 2 && event.webhook.object == "whatsapp_business_account"
        });
        events.assert_dispatched_times::<WhatsappMessageReceived>(3);
        events.assert_dispatched_times::<WhatsappStatusUpdated>(3);

        let messages = events.dispatched::<WhatsappMessageReceived>();
        let contents: Vec<_> = messages
            .iter()
            .map(|event| event.message.message.content().to_owned())
            .collect();

        assert_eq!(contents, ["first", "second", "hello from London"]);
        assert_eq!(messages[0].message.contact_name.as_deref(), Some("Sheena Nelson"));
        assert_eq!(messages[2].message.phone_number_id, "209876543210987");

        let statuses = events.dispatched::<WhatsappStatusUpdated>();
        let states: Vec<_> = statuses
            .iter()
            .map(|event| event.status.status.status.clone())
            .collect();

        assert_eq!(states, ["delivered", "read", "sent"]);

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test(app = app)]
async fn a_message_notification_dispatches_no_status_event(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        let events = event::fake();

        signed(&app, "/api/whatsapp/webhook", fixture!("interactive_list_reply"))
            .await
            .assert_ok();

        events.assert_dispatched_times::<WhatsappWebhookReceived>(1);
        events.assert_dispatched_where::<WhatsappMessageReceived>(|event| {
            event.message.message.content() == "Express" && event.message.display_phone_number == "15550783881"
        });
        events.assert_not_dispatched::<WhatsappStatusUpdated>();

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test(app = app)]
async fn a_status_notification_dispatches_no_message_event(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        let events = event::fake();

        signed(&app, "/api/whatsapp/webhook", fixture!("status_failed"))
            .await
            .assert_ok();

        events.assert_dispatched_times::<WhatsappWebhookReceived>(1);
        events.assert_not_dispatched::<WhatsappMessageReceived>();
        events.assert_dispatched_where::<WhatsappStatusUpdated>(|event| {
            event
                .status
                .error()
                .is_some_and(|error| error.is_outside_message_window())
        });

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test(app = app)]
async fn the_answer_body_is_empty(app: Application) -> laravel::Result<()> {
    let response = signed(&app, "/api/whatsapp/webhook", fixture!("text")).await;

    response.assert_ok();
    assert_eq!(response.text(), "");

    Ok(())
}

#[laravel::test(app = app)]
async fn a_bad_signature_is_unauthorized_and_dispatches_nothing(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        let events = event::fake();
        let body = fixture!("text");
        let forged = sign(fixture!("image"));
        let mut changed = sign(body);
        changed.replace_range(changed.len() - 1.., if changed.ends_with('0') { "1" } else { "0" });

        for header in [forged, changed, "sha256=zzzz".to_owned(), "nonsense".to_owned()] {
            app.post("/api/whatsapp/webhook")
                .header("content-type", "application/json")
                .header(SIGNATURE, header)
                .body(body)
                .await
                .assert_status(401);
        }

        events.assert_nothing_dispatched();

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test(app = app)]
async fn a_missing_signature_is_unauthorized(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        let events = event::fake();

        app.post("/api/whatsapp/webhook")
            .header("content-type", "application/json")
            .body(fixture!("text"))
            .await
            .assert_status(401);

        events.assert_nothing_dispatched();

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test(app = app)]
async fn a_signed_body_that_is_not_a_notification_is_a_bad_request(app: Application) -> laravel::Result<()> {
    app.scope(async || {
        let events = event::fake();

        for body in ["not json", "[1, 2]", "{\"entry\": 3}"] {
            signed(&app, "/api/whatsapp/webhook", body).await.assert_status(400);
        }

        events.assert_nothing_dispatched();

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test(app = app)]
async fn an_unsigned_body_that_is_not_json_is_refused(app: Application) -> laravel::Result<()> {
    // The framework decodes JSON input before the handler runs, so the status is whatever it answers; it must
    // never be a success and nothing may be dispatched.
    app.scope(async || {
        let events = event::fake();
        let response = app
            .post("/api/whatsapp/webhook")
            .header("content-type", "application/json")
            .body("not json")
            .await;

        assert!(response.status().is_client_error(), "{}", response.status());
        events.assert_nothing_dispatched();

        Ok::<_, laravel::Error>(())
    })
    .await
}

#[laravel::test]
async fn a_missing_app_secret_setting_is_a_server_error() {
    let app = configure().with_env("WHATSAPP_VERIFY_TOKEN", VERIFY_TOKEN).create();

    app.scope(async || {
        let events = event::fake();

        signed(&app, "/api/whatsapp/webhook", fixture!("text"))
            .await
            .assert_status(500);
        app.post("/api/whatsapp/webhook")
            .header("content-type", "application/json")
            .body(fixture!("text"))
            .await
            .assert_status(500);

        events.assert_nothing_dispatched();

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test]
async fn a_body_over_the_configured_limit_is_too_large() {
    let app = secrets().with_env("WHATSAPP_WEBHOOK_MAX_BYTES", "100").create();

    app.scope(async || {
        let events = event::fake();

        signed(&app, "/api/whatsapp/webhook", fixture!("text"))
            .await
            .assert_status(413);
        // The size is checked before the signature.
        app.post("/api/whatsapp/webhook")
            .header("content-type", "application/json")
            .body(fixture!("text"))
            .await
            .assert_status(413);

        events.assert_nothing_dispatched();

        Ok::<_, laravel::Error>(())
    })
    .await
    .unwrap();
}

#[laravel::test(app = app)]
async fn other_methods_are_not_allowed(app: Application) -> laravel::Result<()> {
    app.put("/api/whatsapp/webhook").await.assert_status(405);
    app.delete("/api/whatsapp/webhook").await.assert_status(405);

    Ok(())
}

static FAILING_LISTENER_CALLS: AtomicUsize = AtomicUsize::new(0);

#[laravel::test]
async fn a_failing_listener_answers_a_server_error_so_meta_retries() {
    let app = secrets()
        .with_events(|events, _| {
            events.listen(async |_event: Event<WhatsappMessageReceived>| -> laravel::Result<()> {
                if FAILING_LISTENER_CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
                    return Err(laravel::Error::msg("the inbox is down"));
                }

                Ok(())
            });
        })
        .create();

    signed(&app, "/api/whatsapp/webhook", fixture!("text"))
        .await
        .assert_status(500);
    // Meta delivers it again and this time the listener succeeds.
    signed(&app, "/api/whatsapp/webhook", fixture!("text"))
        .await
        .assert_ok();

    assert_eq!(FAILING_LISTENER_CALLS.load(Ordering::SeqCst), 2);
}

// The middleware

#[laravel::test(app = app)]
async fn the_middleware_stores_the_verified_notification_in_the_extensions(app: Application) -> laravel::Result<()> {
    let response = signed(&app, "/api/whatsapp/custom", fixture!("mixed")).await;

    response.assert_ok();
    assert_eq!(response.text(), "verified wamid.mix1,wamid.mix2,wamid.mix3");

    Ok(())
}

#[laravel::test(app = app)]
async fn the_middleware_refuses_what_the_handler_refuses(app: Application) -> laravel::Result<()> {
    app.post("/api/whatsapp/custom")
        .header("content-type", "application/json")
        .body(fixture!("text"))
        .await
        .assert_status(401);
    app.post("/api/whatsapp/custom")
        .header("content-type", "application/json")
        .header(SIGNATURE, sign(fixture!("image")))
        .body(fixture!("text"))
        .await
        .assert_status(401);
    signed(&app, "/api/whatsapp/custom", "not json")
        .await
        .assert_status(400);

    Ok(())
}

#[laravel::test]
async fn the_middleware_answers_413_and_500_like_the_handler() {
    let small = secrets().with_env("WHATSAPP_WEBHOOK_MAX_BYTES", "100").create();

    signed(&small, "/api/whatsapp/custom", fixture!("text"))
        .await
        .assert_status(413);

    let unconfigured = configure().create();

    signed(&unconfigured, "/api/whatsapp/custom", fixture!("text"))
        .await
        .assert_status(500);
}
