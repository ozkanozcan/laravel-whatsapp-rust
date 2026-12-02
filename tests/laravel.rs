//! The Laravel Rust integration: provider, config section, container, channel and `whatsapp:test`.
//! Ports the PHP `WhatsappChannelTest` and the container half of `WhatsappBotTest`.
#![cfg(feature = "laravel")]

use std::sync::Arc;

use laravel::foundation::ApplicationBuilder;
use laravel::notification;
use laravel::notification::Receives;
use laravel::testing::prelude::*;
use laravel_whatsapp::{Whatsapp, WhatsappBot, WhatsappConfig, WhatsappMessage, WhatsappServiceProvider};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "test_access_token";
const PHONE_ID: &str = "1234567890";

struct User {
    name: &'static str,
    phone: Option<&'static str>,
}

impl Receives<Whatsapp> for User {
    fn route(&self) -> Option<String> {
        self.phone.map(str::to_owned)
    }
}

struct Greeting;

#[notification]
impl Greeting {
    #[via(Whatsapp)]
    fn whatsapp(&self, user: &User) -> WhatsappMessage {
        WhatsappMessage::create(format!("Hello {}!", user.name)).preview(false)
    }
}

struct Overridden;

#[notification]
impl Overridden {
    #[via(Whatsapp)]
    fn whatsapp(&self, _user: &User) -> WhatsappMessage {
        WhatsappMessage::create("Hi").to("+905559999999")
    }
}

struct Templated;

#[notification]
impl Templated {
    #[via(Whatsapp)]
    fn whatsapp(&self, _user: &User) -> WhatsappMessage {
        WhatsappMessage::new().template("hello_world", "en", vec![])
    }
}

struct Empty;

#[notification]
impl Empty {
    #[via(Whatsapp)]
    fn whatsapp(&self, _user: &User) -> WhatsappMessage {
        WhatsappMessage::new()
    }
}

struct TooLong;

#[notification]
impl TooLong {
    #[via(Whatsapp)]
    fn whatsapp(&self, _user: &User) -> WhatsappMessage {
        WhatsappMessage::create("x".repeat(4097))
    }
}

fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(WhatsappServiceProvider);
        })
        .with_envs([
            ("WHATSAPP_PHONE_NUMBER_ID", PHONE_ID),
            ("WHATSAPP_ACCESS_TOKEN", TOKEN),
            ("WHATSAPP_RETRY_TIMES", "0"),
            ("WHATSAPP_RETRY_SLEEP_MS", "0"),
        ])
}

fn mocked(server: &MockServer) -> ApplicationBuilder {
    configure().with_env("WHATSAPP_API_URL", format!("{}/v27.0", server.uri()))
}

fn accepted() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "messages": [{ "id": "wamid.abc123" }] }))
}

fn create() -> Application {
    configure().create()
}

#[laravel::test(app = create)]
async fn the_bot_is_resolved_from_the_container(app: Application) -> laravel::Result<()> {
    let bot = app.resolve::<WhatsappBot>().await;

    assert_eq!(bot.config().access_token, TOKEN);
    assert_eq!(bot.config().phone_number_id, PHONE_ID);

    Ok(())
}

#[laravel::test(app = create)]
async fn the_bot_is_a_singleton(app: Application) -> laravel::Result<()> {
    let first: Arc<WhatsappBot> = app.resolve::<WhatsappBot>().await.into();
    let second: Arc<WhatsappBot> = app.resolve::<WhatsappBot>().await.into();

    assert!(Arc::ptr_eq(&first, &second));

    Ok(())
}

#[laravel::test]
async fn the_config_section_reads_the_php_environment_variables() {
    let app = configure()
        .with_envs([
            ("WHATSAPP_TO", "+905551234567"),
            ("WHATSAPP_API_URL", "https://mirror.example/v99.0"),
            ("WHATSAPP_TIMEOUT", "5"),
            ("WHATSAPP_CONNECT_TIMEOUT", "2"),
            ("WHATSAPP_RETRY_TIMES", "7"),
            ("WHATSAPP_RETRY_SLEEP_MS", "250"),
            ("WHATSAPP_PROXY", "http://proxy.example:8080"),
            ("WHATSAPP_LOGGING", "true"),
        ])
        .create();

    let section = app.config().section::<WhatsappConfig>().clone();
    let settings = section.bot_config();

    assert_eq!(settings.phone_number_id, PHONE_ID);
    assert_eq!(settings.access_token, TOKEN);
    assert_eq!(settings.to.as_deref(), Some("+905551234567"));
    assert_eq!(settings.api_url, "https://mirror.example/v99.0");
    assert_eq!(settings.timeout.as_secs(), 5);
    assert_eq!(settings.connect_timeout.as_secs(), 2);
    assert_eq!(settings.retry_times, 7);
    assert_eq!(settings.retry_sleep.as_millis(), 250);
    assert_eq!(settings.proxy.as_deref(), Some("http://proxy.example:8080"));
    assert!(settings.logging);
    assert!(!format!("{section:?}").contains(TOKEN));
}

#[laravel::test]
async fn the_config_section_has_the_php_defaults() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(WhatsappServiceProvider);
        })
        .create();

    let settings = app.config().section::<WhatsappConfig>().bot_config();

    assert_eq!(settings.phone_number_id, "");
    assert_eq!(settings.access_token, "");
    assert_eq!(settings.to, None);
    assert_eq!(settings.api_url, "https://graph.facebook.com/v27.0");
    assert_eq!(settings.timeout.as_secs(), 30);
    assert_eq!(settings.connect_timeout.as_secs(), 10);
    assert_eq!(settings.retry_times, 3);
    assert_eq!(settings.retry_sleep.as_millis(), 1000);
    assert!(settings.proxy.is_none());
    assert!(!settings.logging);
}

#[laravel::test(app = create)]
async fn the_channel_sends_the_notification_message_to_the_notifiable(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();
    let user = User {
        name: "Taylor",
        phone: Some("+905551234567"),
    };

    notification::to(&user).send(Greeting).await?;

    fake.assert_sent_to::<Greeting>(&user);
    fake.assert_sent_to_where::<Greeting>(&user, |sent| {
        sent.message::<Whatsapp>()
            .is_some_and(|message| message.get_text() == Some("Hello Taylor!") && !message.get_preview())
    });

    Ok(())
}

#[laravel::test(app = create)]
async fn a_notifiable_without_a_route_is_skipped(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let fake = notification::fake();
    let user = User {
        name: "Taylor",
        phone: None,
    };

    notification::to(&user).send(Greeting).await?;

    fake.assert_nothing_sent();

    Ok(())
}

async fn first_body(server: &MockServer) -> Value {
    let requests = server.received_requests().await.unwrap_or_default();

    requests
        .first()
        .and_then(|request| serde_json::from_slice(&request.body).ok())
        .unwrap_or_default()
}

async fn mount_messages(server: &MockServer) {
    Mock::given(method("POST"))
        .and(path(format!("/v27.0/{PHONE_ID}/messages")))
        .respond_with(accepted())
        .mount(server)
        .await;
}

async fn send_through_the_channel(
    app: &Application,
    user: &User,
    result: impl AsyncFnOnce(&User) -> laravel::Result<()>,
) -> laravel::Result<()> {
    app.scope(async || result(user).await).await
}

macro_rules! send {
    ($app:expr, $user:expr, $notification:expr) => {
        send_through_the_channel($app, $user, async |user| {
            notification::to(user).send($notification).await
        })
    };
}

#[laravel::test]
async fn a_real_send_posts_to_the_notifiable_number() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_messages(&server).await;

    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        phone: Some("+905551234567"),
    };

    send!(&app, &user, Greeting).await?;

    let body = first_body(&server).await;

    assert_eq!(body["to"], "+905551234567");
    assert_eq!(body["type"], "text");
    assert_eq!(body["text"]["body"], "Hello Taylor!");
    assert_eq!(body["text"]["preview_url"], false);

    Ok(())
}

#[laravel::test]
async fn the_message_recipient_override_wins_over_the_route() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_messages(&server).await;

    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        phone: Some("+905551234567"),
    };

    send!(&app, &user, Overridden).await?;

    assert_eq!(first_body(&server).await["to"], "+905559999999");

    Ok(())
}

#[laravel::test]
async fn the_default_route_uses_the_configured_number() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_messages(&server).await;

    let app = mocked(&server).with_env("WHATSAPP_TO", "+905550000000").create();
    let user = User {
        name: "Taylor",
        phone: Some(Whatsapp::DEFAULT_ROUTE),
    };

    send!(&app, &user, Greeting).await?;

    assert_eq!(first_body(&server).await["to"], "+905550000000");

    Ok(())
}

#[laravel::test]
async fn template_notifications_are_sent_as_templates() -> laravel::Result<()> {
    let server = MockServer::start().await;

    mount_messages(&server).await;

    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        phone: Some("+905551234567"),
    };

    send!(&app, &user, Templated).await?;

    let body = first_body(&server).await;

    assert_eq!(body["type"], "template");
    assert_eq!(body["template"]["name"], "hello_world");

    Ok(())
}

#[laravel::test]
async fn sending_without_any_recipient_fails_before_calling_meta() {
    let server = MockServer::start().await;
    let app = mocked(&server).create();
    let user = User {
        name: "Taylor",
        phone: Some(Whatsapp::DEFAULT_ROUTE),
    };

    let result = send!(&app, &user, Greeting).await;

    assert!(result.is_err_and(|error| error.to_string().contains("phone number")));
    assert!(server.received_requests().await.unwrap_or_default().is_empty());
}

#[laravel::test]
async fn a_message_without_text_or_template_is_refused_where_it_is_built() {
    let app = configure().create();
    let user = User {
        name: "Taylor",
        phone: Some("+1"),
    };

    let result = send!(&app, &user, Empty).await;

    assert!(result.is_err_and(|error| error.to_string().contains("needs text")));
}

#[laravel::test]
async fn a_text_over_4096_characters_is_refused_where_it_is_built() {
    let app = configure().create();
    let user = User {
        name: "Taylor",
        phone: Some("+1"),
    };

    let result = send!(&app, &user, TooLong).await;

    assert!(result.is_err_and(|error| error.to_string().contains("4,096")));
}

#[laravel::test]
async fn the_test_command_sends_a_message() {
    let server = MockServer::start().await;

    mount_messages(&server).await;

    let app = mocked(&server).with_env("WHATSAPP_TO", "+905550000000").create();

    app.command("whatsapp:test --message=hello")
        .await
        .assert_successful()
        .assert_output_contains(PHONE_ID)
        .assert_output_contains("+905550000000")
        .assert_error_output_contains("[+905550000000] successfully");

    let body = first_body(&server).await;

    assert_eq!(body["to"], "+905550000000");
    assert_eq!(body["text"]["body"], "hello");
}

#[laravel::test]
async fn the_test_command_accepts_a_to_option() {
    let server = MockServer::start().await;

    mount_messages(&server).await;

    let app = mocked(&server).with_env("WHATSAPP_TO", "+905550000000").create();

    app.command("whatsapp:test --to=+905551112233")
        .await
        .assert_successful()
        .assert_error_output_contains("[+905551112233] successfully");

    assert_eq!(first_body(&server).await["to"], "+905551112233");
}

#[laravel::test]
async fn the_test_command_skips_sending_without_a_recipient() {
    let server = MockServer::start().await;
    let app = mocked(&server).create();

    app.command("whatsapp:test")
        .await
        .assert_successful()
        .assert_error_output_contains("No recipient phone number provided");

    assert!(server.received_requests().await.unwrap_or_default().is_empty());
}

#[laravel::test]
async fn the_test_command_fails_when_meta_refuses_the_message() {
    let server = MockServer::start().await;

    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({
            "error": { "message": "Session has expired", "code": 190 },
        })))
        .mount(&server)
        .await;

    let app = mocked(&server).with_env("WHATSAPP_TO", "+905550000000").create();

    app.command("whatsapp:test")
        .await
        .assert_failed()
        .assert_error_output_contains("Failed to send test message");
}
