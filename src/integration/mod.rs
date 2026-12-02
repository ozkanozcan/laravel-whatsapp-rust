//! The Laravel Rust integration, behind the `laravel` feature.
//!
//! Everything that touches the framework's API lives in this module so beta changes stay local.
//! The core ([`crate::WhatsappBot`], [`crate::WhatsappMessage`]) never depends on it.

mod channel;
mod command;
mod config;
mod provider;

pub use channel::Whatsapp;
pub use config::WhatsappConfig;
pub use provider::WhatsappServiceProvider;
