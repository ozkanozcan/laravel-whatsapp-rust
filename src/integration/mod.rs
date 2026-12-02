//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local.
//! The core ([`crate::WhatsappBot`], [`crate::WhatsappMessage`]) never depends on it.

mod channel;
mod command;
mod config;
mod provider;
mod webhook;

pub use channel::Whatsapp;
pub use config::WhatsappConfig;
pub use provider::WhatsappServiceProvider;
pub use webhook::{
    VerifyWhatsappWebhook, WhatsappMessageReceived, WhatsappStatusUpdated, WhatsappWebhookConfig,
    WhatsappWebhookReceived, handle_webhook, verify_webhook_challenge, verify_webhook_request,
};
