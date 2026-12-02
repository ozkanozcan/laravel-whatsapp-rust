# laravel-whatsapp

> Part of **OzSuite**, open-source packages for Laravel Rust by Özkan Özcan. See [all OzSuite packages](#ozsuite-packages).

WhatsApp Business Cloud API notifications for [Laravel Rust](https://laravel.com/rust): send text, approved
templates, images, documents, audio and video from notifications, or use the framework-independent client on its own.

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
```

Media must be on a public HTTPS URL. Every method returns Meta's JSON answer (`messages[0].id` is the message id).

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
| `laravel` | yes | Config section, provider, `whatsapp` channel, `whatsapp:test` |

`--no-default-features` leaves only the framework-independent client.

## Testing

```shell
cargo test
```

Tests use a local mock server and never contact Meta. In your own application tests use `notification::fake()` and
assert with `sent.message::<Whatsapp>()`.

## OzSuite packages

OzSuite is a family of open-source packages for Laravel Rust, maintained by Özkan Özcan.

| Crate | What it does |
|---|---|
| [laravel-telegram](https://crates.io/crates/laravel-telegram) | Telegram Bot notification channel |
| **laravel-whatsapp** | WhatsApp Business Cloud API notification channel |
| [laravel-twilio](https://crates.io/crates/laravel-twilio) | Twilio SMS, MMS, WhatsApp and voice notifications |
| [laravel-netgsm](https://crates.io/crates/laravel-netgsm) | NetGSM SMS notifications (Turkey) |
| [laravel-iletimerkezi](https://crates.io/crates/laravel-iletimerkezi) | İleti Merkezi SMS notifications (Turkey) |
| [laravel-qrcode](https://crates.io/crates/laravel-qrcode) | QR codes as SVG or PNG |
| [laravel-barcode](https://crates.io/crates/laravel-barcode) | 1D barcodes: Code 128, EAN, UPC and more |
| [laravel-sqids](https://crates.io/crates/laravel-sqids) | Short, unique ids with Sqids |
| [laravel-hashids](https://crates.io/crates/laravel-hashids) | Hashids, compatible with PHP vinkla/hashids |
| [laravel-captcha](https://crates.io/crates/laravel-captcha) | reCAPTCHA, Cloudflare Turnstile and hCaptcha |
| [laravel-geoip](https://crates.io/crates/laravel-geoip) | IP geolocation with MaxMind, ipinfo and ip-api |
| [laravel-breadcrumbs](https://crates.io/crates/laravel-breadcrumbs) | Breadcrumbs with HTML and JSON-LD output |
| [laravel-slug](https://crates.io/crates/laravel-slug) | URL slugs for models, Turkish-aware |

## License

MIT, see [LICENSE](LICENSE).
