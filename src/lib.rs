//! WhatsApp Business Cloud API notifications for [Laravel Rust](https://laravel.com/rust).
//!
//! The crate has two layers:
//!
//! - The **core** ([`WhatsappBot`], [`WhatsappMessage`], [`Error`]) does not depend on any
//!   framework and compiles with `--no-default-features`.
//! - The **`laravel` feature** (on by default) adds the integration in [`integration`]: a config
//!   section, the [`WhatsappServiceProvider`], the `whatsapp` notification channel and the
//!   `whatsapp:test` command.
//!
//! The [`webhook`] module (framework independent) answers Meta's verification handshake, checks the
//! `X-Hub-Signature-256` signature and decodes notifications into typed structs; the `laravel`
//! feature adds ready route handlers and events for it.
//!
//! The access token, verify token and app secret are never logged and is stripped from transport errors.

mod bot;
mod error;
mod message;
pub mod messages;
pub mod webhook;

#[cfg(feature = "laravel")]
pub mod integration;

pub use bot::{BotConfig, DEFAULT_API_URL, WhatsappBot};
pub use error::{ApiError, ChannelError, Error, Result};
pub use message::WhatsappMessage;
pub use webhook::{
    InboundMessage, StatusUpdate, Webhook, WebhookConfig, WebhookError, parse_webhook, verify_challenge,
    verify_signature,
};

#[cfg(feature = "laravel")]
pub use integration::{
    VerifyWhatsappWebhook, Whatsapp, WhatsappConfig, WhatsappMessageReceived, WhatsappServiceProvider,
    WhatsappStatusUpdated, WhatsappWebhookConfig, WhatsappWebhookReceived, handle_webhook, verify_webhook_challenge,
};
