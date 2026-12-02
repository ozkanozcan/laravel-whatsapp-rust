use ::laravel::notification;

use crate::bot::WhatsappBot;
use crate::message::WhatsappMessage;

/// WhatsApp's limit for the body of a text message.
const MAX_TEXT_CHARS: usize = 4096;

/// The `whatsapp` notification channel.
///
/// A notification builds a [`WhatsappMessage`] with `#[via(Whatsapp)]`, and the notifiable
/// implements `Receives<Whatsapp>` to return its phone number. The recipient is the message's own
/// [`to`](WhatsappMessage::to) override first, then the notifiable's route, then the configured
/// `WHATSAPP_TO`. Return `Some(Whatsapp::DEFAULT_ROUTE.to_owned())` from `route` to use the
/// configured number, or `None` to skip WhatsApp for that notifiable.
#[derive(Debug, Clone, Copy)]
pub struct Whatsapp;

impl Whatsapp {
    /// A route that means "use the configured default recipient".
    pub const DEFAULT_ROUTE: &'static str = "";
}

#[notification::channel(name = "whatsapp")]
impl Whatsapp {
    async fn send(route: String, message: WhatsappMessage) -> ::laravel::Result<()> {
        let bot = ::laravel::resolve::<WhatsappBot>().await?;

        bot.deliver(Some(&route), message).await?;

        Ok(())
    }

    fn check(message: &WhatsappMessage) -> ::laravel::Result<()> {
        if message.is_template() {
            return Ok(());
        }

        let text = message.get_text().unwrap_or_default();

        if text.is_empty() {
            return Err(::laravel::abort_with(
                500,
                "a WhatsApp message needs text or a template",
            ));
        }

        if text.chars().count() > MAX_TEXT_CHARS {
            return Err(::laravel::abort_with(
                500,
                "a WhatsApp text message holds at most 4,096 characters",
            ));
        }

        Ok(())
    }
}
