use std::fmt;

use ::laravel::config::Section;
use ::laravel::event::Event;
use ::laravel::http::{Middleware, Next, Request, Response};

use crate::webhook::{
    DEFAULT_MAX_WEBHOOK_BYTES, InboundMessage, SIGNATURE_HEADER, StatusUpdate, Webhook, WebhookConfig, WebhookError,
};

/// The `whatsapp_webhook` configuration section, read from the environment.
///
/// It is discovered by [`WhatsappServiceProvider`](crate::WhatsappServiceProvider) next to
/// [`WhatsappConfig`](crate::WhatsappConfig), which the webhook does not need.
#[derive(Clone, Section)]
pub struct WhatsappWebhookConfig {
    /// The verify token you typed in the Meta app dashboard (Webhooks > Configure).
    #[env("WHATSAPP_VERIFY_TOKEN")]
    pub verify_token: String,
    /// The app secret of the Meta app (App settings > Basic), which signs every notification.
    #[env("WHATSAPP_APP_SECRET")]
    pub app_secret: String,
    /// The largest notification body accepted, in bytes. The framework's own body limit
    /// (`LimitBody`, 2 MB by default) applies first.
    #[env("WHATSAPP_WEBHOOK_MAX_BYTES", default = 4_194_304)]
    pub max_body_bytes: usize,
}

impl fmt::Debug for WhatsappWebhookConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("WhatsappWebhookConfig")
            .field(&self.webhook_config())
            .finish()
    }
}

impl WhatsappWebhookConfig {
    /// The framework-independent webhook settings for this section.
    #[must_use]
    pub fn webhook_config(&self) -> WebhookConfig {
        WebhookConfig {
            verify_token: self.verify_token.clone(),
            app_secret: self.app_secret.clone(),
            max_body_bytes: if self.max_body_bytes == 0 {
                DEFAULT_MAX_WEBHOOK_BYTES
            } else {
                self.max_body_bytes
            },
        }
    }
}

/// A verified notification arrived. Dispatched once per notification, before the
/// [`WhatsappMessageReceived`] and [`WhatsappStatusUpdated`] events it contains.
#[derive(Debug, Clone, Event)]
pub struct WhatsappWebhookReceived {
    /// The whole notification.
    pub webhook: Webhook,
}

/// A customer sent a message. Dispatched once per inbound message of a verified notification.
#[derive(Debug, Clone, Event)]
pub struct WhatsappMessageReceived {
    /// The message, with the business phone number and the sender's profile name.
    pub message: InboundMessage,
}

/// A message you sent changed state (sent, delivered, read or failed). Dispatched once per status
/// of a verified notification.
#[derive(Debug, Clone, Event)]
pub struct WhatsappStatusUpdated {
    /// The delivery update, with the business phone number.
    pub status: StatusUpdate,
}

fn refuse(error: &WebhookError, what: &str) -> ::laravel::Error {
    tracing::warn!(%error, "[LaravelWhatsapp] Webhook {what} refused");

    let message = match error {
        WebhookError::MissingVerifyToken | WebhookError::MissingAppSecret => "WhatsApp webhook is not configured.",
        WebhookError::InvalidVerifyToken => "Forbidden.",
        WebhookError::InvalidSignature(_) => "Invalid signature.",
        WebhookError::PayloadTooLarge(_) => "Payload too large.",
        _ => "Bad request.",
    };

    ::laravel::abort_with(error.status(), message)
}

async fn settings() -> ::laravel::Result<WebhookConfig> {
    Ok((*::laravel::resolve::<WebhookConfig>().await?).clone())
}

/// Answer Meta's `GET` verification handshake with `hub.challenge` as plain text.
///
/// `403` for a wrong verify token, `400` for a request that is not a subscribe request with a
/// challenge, `500` when `WHATSAPP_VERIFY_TOKEN` is not set. Mount it with [`handle_webhook`] on
/// the same path:
///
/// ```ignore
/// routing.api(|route| {
///     route.get("/whatsapp/webhook", laravel_whatsapp::verify_webhook_challenge);
///     route.post("/whatsapp/webhook", laravel_whatsapp::handle_webhook);
/// });
/// ```
///
/// # Errors
///
/// The statuses above.
pub async fn verify_webhook_challenge(request: Request) -> ::laravel::Result<String> {
    let config = settings().await?;

    config
        .verify_challenge(request.uri().query().unwrap_or_default())
        .map_err(|error| refuse(&error, "verification"))
}

/// Verify the signature of a `POST` notification over the raw body and decode it.
///
/// The request's input must be loaded (handlers always are; middleware must call
/// `request.load_input()` first).
///
/// # Errors
///
/// `413` for a body over `WHATSAPP_WEBHOOK_MAX_BYTES`, `401` for a missing or wrong
/// `X-Hub-Signature-256`, `400` for a body that is not a notification, `500` when
/// `WHATSAPP_APP_SECRET` is not set.
pub async fn verify_webhook_request(request: &Request) -> ::laravel::Result<Webhook> {
    let config = settings().await?;
    let body = request
        .content()
        .ok_or_else(|| refuse(&WebhookError::InvalidPayload("a multipart body".to_owned()), "payload"))?;

    config
        .receive(body, request.header(SIGNATURE_HEADER).unwrap_or_default())
        .map_err(|error| refuse(&error, "notification"))
}

/// The `POST` route handler: verify the signature, decode the notification and dispatch
/// [`WhatsappWebhookReceived`], then one [`WhatsappMessageReceived`] per message and one
/// [`WhatsappStatusUpdated`] per status.
///
/// Answers `200` once every listener succeeded. When a listener fails the answer is `500`, so Meta
/// delivers the notification again: make listeners idempotent (Meta may also repeat a delivery on
/// its own), for example by message id. Bad signatures get `401`, bad bodies `400`. When
/// [`VerifyWhatsappWebhook`] ran first, its verified notification is reused.
///
/// Mount it outside CSRF protection (an `api` route); see [`verify_webhook_challenge`].
///
/// # Errors
///
/// See [`verify_webhook_request`], and `500` for a failing listener.
pub async fn handle_webhook(request: Request) -> ::laravel::Result<&'static str> {
    let webhook = match request.extension::<Webhook>() {
        Some(webhook) => webhook.clone(),
        None => verify_webhook_request(&request).await?,
    };

    let messages = webhook.messages();
    let statuses = webhook.statuses();

    tracing::debug!(
        messages = messages.len(),
        statuses = statuses.len(),
        "[LaravelWhatsapp] Webhook received"
    );

    WhatsappWebhookReceived { webhook }
        .dispatch()
        .await
        .map_err(listener_failed)?;

    for message in messages {
        WhatsappMessageReceived { message }
            .dispatch()
            .await
            .map_err(listener_failed)?;
    }

    for status in statuses {
        WhatsappStatusUpdated { status }
            .dispatch()
            .await
            .map_err(listener_failed)?;
    }

    Ok("")
}

fn listener_failed(error: ::laravel::Error) -> ::laravel::Error {
    tracing::warn!(%error, "[LaravelWhatsapp] Webhook listener failed, Meta will retry");

    ::laravel::abort_with(500, "WhatsApp webhook listener failed.")
}

/// Middleware that refuses a notification without a valid signature (`401`) or with a bad body
/// (`400`), and stores the verified [`Webhook`] in the request extensions, for an application that
/// handles notifications itself:
///
/// ```ignore
/// async fn whatsapp_webhook(request: Request) -> laravel::Result<&'static str> {
///     let webhook = request.extension::<laravel_whatsapp::Webhook>().or_abort(500)?;
///     for message in webhook.messages() { /* ... */ }
///     Ok("")
/// }
///
/// route.post("/whatsapp/webhook", whatsapp_webhook).middleware(VerifyWhatsappWebhook);
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct VerifyWhatsappWebhook;

impl Middleware for VerifyWhatsappWebhook {
    async fn handle(&self, mut request: Request, next: Next) -> ::laravel::Result<Response> {
        request.load_input().await?;

        let webhook = verify_webhook_request(&request).await?;
        request.extensions_mut().insert(webhook);

        Ok(next.run(request).await)
    }
}
