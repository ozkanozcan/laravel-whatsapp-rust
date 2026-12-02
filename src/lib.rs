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
//! The access token is never logged and is stripped from transport errors.

mod bot;
mod error;
mod message;
pub mod messages;

#[cfg(feature = "laravel")]
pub mod integration;

pub use bot::{BotConfig, DEFAULT_API_URL, WhatsappBot};
pub use error::{ApiError, ChannelError, Error, Result};
pub use message::WhatsappMessage;

#[cfg(feature = "laravel")]
pub use integration::{Whatsapp, WhatsappConfig, WhatsappServiceProvider};
