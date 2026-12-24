# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project follows
[Semantic Versioning](https://semver.org/) (0.x releases may change the API between minor versions).

## [0.1.7] - 2026-12-25

### Changed

- Accept Laravel Rust 0.5 as well as 0.1 to 0.4 (`laravel-rust = ">=0.1, <0.6"`). No code changes; the package builds
  and its tests pass on 0.5.

## [0.1.6] - 2026-12-18

### Changed

- The `laravel` feature now accepts Laravel Rust 0.4 as well as 0.1 to 0.3 (`laravel-rust = ">=0.1, <0.5"`). No code
  changes; the package builds and its tests pass on 0.4.

## [0.1.5] - 2026-12-09

### Changed

- The `laravel` feature now accepts Laravel Rust 0.3 as well as 0.1 and 0.2 (`laravel-rust = ">=0.1, <0.4"`). No
  code changes; the package builds and its tests pass on 0.3.

## [0.1.4] - 2026-12-05

### Changed

- The `laravel` feature now accepts Laravel Rust 0.2 as well as 0.1 (`laravel-rust = ">=0.1, <0.3"`). No code
  changes; the package builds and its tests pass on both lines.

## [0.1.3] - 2026-12-02

### Added

- Webhooks, framework independent in the new `webhook` module: `verify_challenge` (the `GET` handshake, constant-time
  token check, an empty configured token always refuses), `verify_signature` (`X-Hub-Signature-256` HMAC-SHA256 over
  the raw body, constant time, a missing app secret always refuses), `parse_webhook` and `WebhookConfig::receive` (body
  size limit, signature, decoding). `WebhookError::status()` gives the HTTP status to answer.
- Typed notifications: `Webhook`, entries, changes, metadata, contacts, messages (text, image, document, audio, video,
  sticker, location, button, interactive button and list replies, reaction, context, errors) and statuses (sent,
  delivered, read, failed with errors, conversation, pricing). `Webhook::messages()` and `Webhook::statuses()` flatten
  them into `InboundMessage` and `StatusUpdate`; `StatusUpdate::error()` returns an `ApiError`.
- `WhatsappBot::mark_as_read(message_id)`.
- Laravel Rust: the `whatsapp_webhook` config section (`WHATSAPP_VERIFY_TOKEN`, `WHATSAPP_APP_SECRET`,
  `WHATSAPP_WEBHOOK_MAX_BYTES`), a `WebhookConfig` container singleton, the `verify_webhook_challenge` and
  `handle_webhook` route handlers, the `VerifyWhatsappWebhook` middleware and the `WhatsappWebhookReceived`,
  `WhatsappMessageReceived` and `WhatsappStatusUpdated` events. Routes are not registered automatically.

## [0.1.2] - 2026-12-02

### Fixed

- The access token is replaced with `[REDACTED]` in Meta's error description, like the PHP package does, in case Meta
  echoes it back.

### Added

- `fixtures/whatsapp.json`, shared with the PHP package: request URLs, payloads, recipient resolution, error helpers,
  retries, token redaction and credential checks, run by `tests/fixtures.rs`.

## [0.1.1] - 2026-12-02

### Changed

- README states that this is a community package, not an official Laravel package, and links to the full list of OzSuite packages.

## [0.1.0] - 2026-12-02

First release, a Rust port of the PHP package `ozkanozcan/laravel-whatsapp`.

### Added

- `WhatsappMessage` builder: text, link preview flag, recipient override and approved template messages with
  components.
- `WhatsappBot` async client: `send_message`, `send_template`, `send_image`, `send_document`, `send_audio`,
  `send_video` and a raw `request`, with timeouts, proxy support, configurable API base URL and retry on rate limits.
- Typed errors: `ApiError` (`WhatsappApiException`) and `ChannelError` (`WhatsappChannelException`).
- `laravel` feature (default): `WhatsappConfig` section with the same `WHATSAPP_*` variables as the PHP package,
  `WhatsappServiceProvider` (bot singleton in the container), the `whatsapp` notification channel and the
  `whatsapp:test` command.

### Changed compared with the PHP package

- Error helpers follow Meta's documented codes: `is_invalid_token` also matches code 190, `is_rate_limit` also matches
  130429, 80007, 4 and HTTP 429, `is_invalid_phone_number` matches 131009 and `is_phone_number_not_on_whatsapp` matches
  131026. The PHP package used 130472 (a marketing experiment code) and 131030 (recipient not on the test allow list)
  for these; the latter is now `is_recipient_not_allowed`.
- Retries trigger on HTTP 429 or code 130429, not only on `error.code == 429`.
- The default API URL is `https://graph.facebook.com/v27.0` (the PHP default, v20.0, is outdated).
- `send_template` includes `recipient_type`, like every other message.
- The token check applies to the raw `request` as well.
- The channel refuses empty text messages and texts over 4,096 characters before sending.
- Transport errors are returned as `Error::Http` with the request URL removed.
- The `en` and `tr` strings are constants in `laravel_whatsapp::messages`; Laravel Rust 0.1 has no translation system.
- No facade: resolve `WhatsappBot` from the container instead.
