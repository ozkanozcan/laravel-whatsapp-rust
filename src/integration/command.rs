use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use crate::bot::WhatsappBot;
use crate::message::WhatsappMessage;

const DEFAULT_TEST_MESSAGE: &str = "\u{2705} *Laravel WhatsApp Notifier*\nYour WhatsApp Business integration is configured correctly and ready to send notifications.";

/// Send a test message to verify your WhatsApp Business configuration.
#[command("whatsapp:test")]
pub async fn whatsapp_test(
    /// Override the recipient phone number (E.164 format, e.g. +905551234567).
    #[arg(long)]
    to: Option<String>,
    /// Custom test message text.
    #[arg(long)]
    message: Option<String>,
    console: &mut Console,
    bot: Inject<WhatsappBot>,
) -> u8 {
    console.info("Testing WhatsApp Business Cloud API connection...");
    console.new_line();

    let to = to
        .filter(|to| !to.trim().is_empty())
        .or_else(|| bot.config().to.clone());

    let Some(to) = to else {
        console.warn(
            "No recipient phone number provided. Set WHATSAPP_TO in your .env or pass --to option. Skipping message send.",
        );

        return 0;
    };

    let phone_number_id = &bot.config().phone_number_id;

    console.line(format!(
        "Phone Number ID: {}",
        if phone_number_id.is_empty() {
            "(not set)"
        } else {
            phone_number_id
        }
    ));
    console.line(format!("Recipient: {to}"));
    console.new_line();

    let text = message
        .filter(|message| !message.is_empty())
        .unwrap_or_else(|| DEFAULT_TEST_MESSAGE.to_owned());

    match bot.send_message(&to, WhatsappMessage::create(text)).await {
        Ok(_) => {
            console.success(format!("Test message sent to [{to}] successfully!"));

            0
        }
        Err(error) => {
            console.error(format!("Failed to send test message: {error}"));

            1
        }
    }
}
