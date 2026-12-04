# laravel-whatsapp

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. A community package, not an official Laravel package. See [all OzSuite packages](https://github.com/ozkanozcan/laravel-rust-packages).

WhatsApp Business Cloud API notifications for [Laravel Rust](https://laravel.com/rust): send text, approved
templates, images, documents, audio and video from notifications, receive inbound messages and delivery statuses
through a signed webhook, or use the framework-independent client on its own.

> **Beta.** Laravel Rust is pre-1.0 and its API may still change. This crate follows it and may change with it.

It is the Rust counterpart of the PHP package [`ozkanozcan/laravel-whatsapp`](https://github.com/ozkanozcan/laravel-whatsapp)
for Laravel, with the same message builder, the same client methods, the same typed errors, the same `WHATSAPP_*`
environment variables and a `whatsapp:test` command.

## Install

```shell
cargo add laravel-whatsapp
```

Register the provider in `src/app.rs`:

```rust
Application::configure().with_providers(|providers| {
    providers.add(laravel_whatsapp::WhatsappServiceProvider);
})
```

## Configuration

Set these in `.env` (names and defaults match the PHP `config/whatsapp.php`):

| Variable | Default | Description |
| --- | --- | --- |
| `WHATSAPP_PHONE_NUMBER_ID` | | Phone Number ID from Meta (WhatsApp > API Setup), not the number itself |
| `WHATSAPP_ACCESS_TOKEN` | | System User token (production) or temporary token |
| `WHATSAPP_TO` | | Default recipient, E.164 (`+905551234567`) |
| `WHATSAPP_API_URL` | `https://graph.facebook.com/v27.0` | Graph API base URL including the version |
| `WHATSAPP_TIMEOUT` | `30` | Request timeout, seconds |
| `WHATSAPP_CONNECT_TIMEOUT` | `10` | Connect timeout, seconds |
| `WHATSAPP_RETRY_TIMES` | `3` | Retries when rate limited |
| `WHATSAPP_RETRY_SLEEP_MS` | `1000` | Wait between retries, milliseconds |
| `WHATSAPP_PROXY` | | Proxy URL |
| `WHATSAPP_LOGGING` | `false` | Emit a debug event for every message |
| `WHATSAPP_VERIFY_TOKEN` | | Webhook verify token, the string you type in the Meta dashboard (webhooks only) |
| `WHATSAPP_APP_SECRET` | | Meta app secret (App settings > Basic), checks webhook signatures (webhooks only) |
| `WHATSAPP_WEBHOOK_MAX_BYTES` | `4194304` | Largest webhook body accepted, bytes |

Example `.env`:

```dotenv
WHATSAPP_PHONE_NUMBER_ID=123456789012345
WHATSAPP_ACCESS_TOKEN=
WHATSAPP_TO=+905551234567
# Webhooks (optional)
WHATSAPP_VERIFY_TOKEN=
WHATSAPP_APP_SECRET=
```

Keep the token and both webhook secrets in `.env` only. None of them is ever logged or shown by `Debug`.

Verify the setup:

```shell
cargo run -- whatsapp:test --to=+905551234567 --message="Hello"
```

## Sending a notification

```rust
use laravel::notification;
use laravel::notification::Receives;
use laravel_whatsapp::{Whatsapp, WhatsappMessage};

impl Receives<Whatsapp> for User {
    fn route(&self) -> Option<String> {
        self.whatsapp_phone.clone()
    }
}

pub struct OrderShipped {
    pub order_id: i64,
}

#[notification]
impl OrderShipped {
    #[via(Whatsapp)]
    fn whatsapp(&self, _user: &User) -> WhatsappMessage {
        WhatsappMessage::create(format!("*Order shipped!*\nOrder: #{}", self.order_id)).preview(false)
    }
}

notification::to(&user).queue(OrderShipped { order_id: 7 }).await?;
```

The recipient is chosen in this order, like the PHP package: the message's own `.to(number)`, then the notifiable's
route, then `WHATSAPP_TO`. `route` returning `None` skips WhatsApp for that notifiable; returning
`Some(Whatsapp::DEFAULT_ROUTE.to_owned())` means "use `WHATSAPP_TO`". See [`examples/notification.rs`](examples/notification.rs).

## Templates

WhatsApp allows free-form text only within 24 hours after the customer last wrote. Otherwise use an approved template:

```rust
WhatsappMessage::new().template(
    "order_shipped",
    "tr",
    vec![serde_json::json!({
        "type": "body",
        "parameters": [{ "type": "text", "text": "#1234" }],
    })],
)
```

## Using the client directly

The bot is a container singleton (`laravel::resolve::<WhatsappBot>().await?` or `Inject<WhatsappBot>`). There is no
facade in Rust. Without the framework:

```rust
use laravel_whatsapp::{BotConfig, WhatsappBot, WhatsappMessage};

let bot = WhatsappBot::new(BotConfig::new("123456789012345", "EAAx..."))?;

bot.send_message("+905551234567", "Hello World!").await?;
bot.send_message("+905551234567", WhatsappMessage::create("https://example.com").preview(true)).await?;
bot.send_template("+905551234567", "hello_world", "en_US", vec![]).await?;
bot.send_image("+905551234567", "https://example.com/photo.jpg", Some("Caption")).await?;
bot.send_document("+905551234567", "https://example.com/r.pdf", Some("Report"), Some("report.pdf")).await?;
bot.send_audio("+905551234567", "https://example.com/voice.mp3").await?;
bot.send_video("+905551234567", "https://example.com/clip.mp4", None).await?;
bot.mark_as_read("wamid.HBgM...").await?; // an inbound message id from a webhook
```

Media must be on a public HTTPS URL. Every method returns Meta's JSON answer (`messages[0].id` is the message id).

## Webhooks

Meta sends inbound messages and delivery statuses (sent, delivered, read, failed) to a webhook URL. The crate answers
the verification handshake, checks the `X-Hub-Signature-256` signature over the raw body in constant time, decodes the
notification into typed structs and dispatches events. Routes are not registered for you; mount them yourself.

### 1. Mount the routes

```rust
use laravel_whatsapp::{handle_webhook, verify_webhook_challenge};

.with_routing(|routing, _| {
    // API routes are outside CSRF protection, as Meta's servers cannot send a CSRF token.
    routing.api(|route| {
        route.get("/whatsapp/webhook", verify_webhook_challenge);
        route.post("/whatsapp/webhook", handle_webhook);
    });
})
```

Then in the Meta app dashboard (WhatsApp > Configuration), set the callback URL to
`https://your-app.example/api/whatsapp/webhook`, the verify token to your `WHATSAPP_VERIFY_TOKEN`, and subscribe to the
`messages` field. Set `WHATSAPP_APP_SECRET` to the app secret.

| Request | Answer |
| --- | --- |
| `GET` with `hub.mode=subscribe` and the right `hub.verify_token` | `200` with `hub.challenge` as plain text |
| `GET` with a wrong verify token | `403` |
| `GET` that is not a subscribe request with a challenge | `400` |
| `POST` with a missing or wrong signature | `401` |
| `POST` whose body is not a notification (or not JSON) | `400` |
| `POST` larger than `WHATSAPP_WEBHOOK_MAX_BYTES` (or the framework's `LimitBody`, 2 MB by default) | `413` |
| `POST` where a listener returns an error | `500`, so Meta delivers it again |
| `POST` verified and every listener succeeded | `200` |
| Any other method | `405` |
| `WHATSAPP_VERIFY_TOKEN` or `WHATSAPP_APP_SECRET` not set | `500`, never a success |

Laravel Rust reads a JSON body before the handler runs, so a body that is not JSON gets `400` even before its signature
is checked. Nothing is dispatched for it.

### 2. React to the events

```rust
use laravel::event::Event;
use laravel_whatsapp::{WhatsappBot, WhatsappMessageReceived, WhatsappStatusUpdated};

.with_events(|events, _| {
    events.listen(async |event: Event<WhatsappMessageReceived>| -> laravel::Result<()> {
        let inbound = &event.message;
        tracing::info!(from = %inbound.message.from, name = ?inbound.contact_name, text = inbound.message.content());

        let bot = laravel::resolve::<WhatsappBot>().await?;
        bot.mark_as_read(&inbound.message.id).await?;

        Ok(())
    });
    events.listen(async |event: Event<WhatsappStatusUpdated>| {
        if let Some(error) = event.status.error() {
            tracing::warn!(message_id = %event.status.status.id, code = error.code(), "WhatsApp delivery failed");
        }
    });
})
```

Each notification dispatches `WhatsappWebhookReceived` (the whole `Webhook`) once, then one `WhatsappMessageReceived`
per message and one `WhatsappStatusUpdated` per status. If a listener returns an error, Meta receives a `500` and
retries the whole notification, and Meta may also repeat a delivery on its own, so make listeners idempotent (for
example by message id) and dispatch a queued job for slow work.

`WebhookMessage` carries `kind` (`text`, `image`, `document`, `audio`, `video`, `sticker`, `location`, `button`,
`interactive`, `reaction`, ...) and the matching typed field, plus `context` for replies. `content()` returns the text,
button label, interactive reply title or media caption; `media()` returns the media id and type to download.
`StatusUpdate::error()` turns a failed status into an `ApiError`, so `is_outside_message_window()` and the other helpers
work on it.

To handle notifications yourself, put the `VerifyWhatsappWebhook` middleware on your `POST` route: it answers `401` or
`400` as above and leaves the verified `Webhook` in `request.extension::<Webhook>()`.

### Without the framework

```rust
use laravel_whatsapp::webhook::SIGNATURE_HEADER;
use laravel_whatsapp::WebhookConfig;

let config = WebhookConfig::new(verify_token, app_secret);

// GET: answer 200 with the challenge, or error.status() (403, 400 or 500).
let challenge = config.verify_challenge(raw_query_string)?;

// POST: raw body bytes exactly as received and the X-Hub-Signature-256 header value.
let webhook = config.receive(&body, signature_header)?;
for inbound in webhook.messages() { /* ... */ }
for status in webhook.statuses() { /* ... */ }
```

`verify_challenge`, `verify_signature` and `parse_webhook` are also available as free functions. Every `WebhookError`
has a `status()` with the HTTP status to answer.

## Errors

`Error::Api(ApiError)` carries `code()`, `description()`, `sub_code()` and helpers `is_rate_limit()`,
`is_invalid_token()`, `is_invalid_phone_number()`, `is_phone_number_not_on_whatsapp()`, `is_recipient_not_allowed()` and
`is_outside_message_window()`. `Error::Channel(ChannelError)` covers a missing token, phone number id or recipient;
`Error::Http` covers transport failures. The access token never appears in errors, logs or `Debug` output.

The `en` and `tr` messages of the PHP package are constants in `laravel_whatsapp::messages` (Laravel Rust has no
translation system yet).

## Feature flags

| Feature | Default | Adds |
| --- | --- | --- |
| `laravel` | yes | Config sections, provider, `whatsapp` channel, `whatsapp:test`, webhook handlers and events |

`--no-default-features` leaves only the framework-independent client and the `webhook` module.

## Testing

```shell
cargo test
```

Tests use a local mock server and never contact Meta. The PHP package and this crate share
`fixtures/whatsapp.json` (request URLs, payloads, recipient resolution, error helpers, retries, token redaction), and
both test suites run every case in it, so the two stay provably equal. Webhook tests use realistic, signed Meta
notifications from `fixtures/webhooks/`. In your own application tests use `notification::fake()` and
assert with `sent.message::<Whatsapp>()`.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan. The full, up-to-date list lives at [ozkanozcan/laravel-rust-packages](https://github.com/ozkanozcan/laravel-rust-packages).

## Support and custom work

This package is built and maintained by [Özkan Özcan](https://ozkanozcan.com). See it running in the
[live demo](https://rustdemo.ozkanozcan.com).

Need a fix sooner, a custom feature, a port of another Laravel package, or a project moved to Laravel Rust?
[Hire me](https://ozkanozcan.com/laravel-rust/?utm_source=github&utm_medium=readme&utm_campaign=laravel-whatsapp-rust): I reply within one working day.

## License

MIT, see [LICENSE](LICENSE).
