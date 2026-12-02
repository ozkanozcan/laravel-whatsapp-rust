//! Webhooks: the verification handshake, the `X-Hub-Signature-256` check and typed notifications.
//!
//! Meta calls your webhook URL twice over its life:
//!
//! 1. A `GET` handshake when you save the URL in the app dashboard: answer `hub.challenge` with
//!    [`verify_challenge`] (or [`WebhookConfig::verify_challenge`]).
//! 2. A signed `POST` for every notification: check the signature over the raw body with
//!    [`verify_signature`], then decode it with [`parse_webhook`]. [`WebhookConfig::receive`] does
//!    the size check, the signature check and the decoding in one call.
//!
//! Nothing here depends on a framework. The Laravel Rust handlers live in
//! [`integration`](crate::integration). Secrets are compared in constant time and never logged.

use std::collections::HashMap;
use std::fmt;

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::error::ApiError;

/// The request header that carries Meta's HMAC of the body.
pub const SIGNATURE_HEADER: &str = "X-Hub-Signature-256";

/// The largest notification body [`WebhookConfig::receive`] accepts unless configured otherwise
/// (4 MiB).
pub const DEFAULT_MAX_WEBHOOK_BYTES: usize = 4 << 20;

/// Delivery state of an outbound message: it left WhatsApp's servers.
pub const STATUS_SENT: &str = "sent";
/// Delivery state of an outbound message: it reached the recipient's device.
pub const STATUS_DELIVERED: &str = "delivered";
/// Delivery state of an outbound message: the recipient read it.
pub const STATUS_READ: &str = "read";
/// Delivery state of an outbound message: it could not be delivered; see [`StatusUpdate::error`].
pub const STATUS_FAILED: &str = "failed";

/// Why a webhook request was refused. Every variant is permanent: delivering the same request
/// again cannot succeed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WebhookError {
    /// The configured verify token is empty (`WHATSAPP_VERIFY_TOKEN`). The handshake is refused
    /// rather than accepted.
    #[error("WhatsApp webhook verify token is not configured. Set WHATSAPP_VERIFY_TOKEN in your .env file.")]
    MissingVerifyToken,
    /// `hub.verify_token` does not match the configured token.
    #[error("WhatsApp webhook verify token does not match.")]
    InvalidVerifyToken,
    /// The handshake query is not a subscribe request with a challenge.
    #[error("Invalid WhatsApp webhook verification request: {0}.")]
    InvalidVerifyRequest(&'static str),
    /// The configured app secret is empty (`WHATSAPP_APP_SECRET`). Signatures cannot be verified,
    /// so every notification is refused.
    #[error("WhatsApp webhook app secret is not configured. Set WHATSAPP_APP_SECRET in your .env file.")]
    MissingAppSecret,
    /// The `X-Hub-Signature-256` header is missing, malformed or does not match the body.
    #[error("Invalid WhatsApp webhook signature: {0}.")]
    InvalidSignature(&'static str),
    /// The body is larger than the configured limit.
    #[error("WhatsApp webhook payload is larger than {0} bytes.")]
    PayloadTooLarge(usize),
    /// The body is not valid JSON of the Cloud API notification shape.
    #[error("Invalid WhatsApp webhook payload: {0}")]
    InvalidPayload(String),
}

impl WebhookError {
    /// The HTTP status a webhook endpoint answers with: `403` for a wrong verify token, `400` for
    /// a malformed handshake or body, `401` for a bad signature, `413` for a body over the limit
    /// and `500` for a missing secret (a server misconfiguration, never a success).
    #[must_use]
    pub fn status(&self) -> u16 {
        match self {
            Self::MissingVerifyToken | Self::MissingAppSecret => 500,
            Self::InvalidVerifyToken => 403,
            Self::InvalidVerifyRequest(_) | Self::InvalidPayload(_) => 400,
            Self::InvalidSignature(_) => 401,
            Self::PayloadTooLarge(_) => 413,
        }
    }
}

/// Answer Meta's verification handshake.
///
/// `query` is the raw query string of the `GET` request (`hub.mode=subscribe&hub.verify_token=..&
/// hub.challenge=..`, with or without a leading `?`). Returns the challenge to write back as the
/// `200` body. The token is compared in constant time, and an empty `verify_token` always refuses.
///
/// # Errors
///
/// [`WebhookError::MissingVerifyToken`], [`WebhookError::InvalidVerifyRequest`] or
/// [`WebhookError::InvalidVerifyToken`].
pub fn verify_challenge(query: &str, verify_token: &str) -> Result<String, WebhookError> {
    if verify_token.is_empty() {
        return Err(WebhookError::MissingVerifyToken);
    }

    let params: HashMap<String, String> = form_urlencoded::parse(query.trim_start_matches('?').as_bytes())
        .into_owned()
        .collect();
    let param = |name: &str| params.get(name).map_or("", String::as_str);

    if param("hub.mode") != "subscribe" {
        return Err(WebhookError::InvalidVerifyRequest("hub.mode must be subscribe"));
    }

    if !secure_equal(param("hub.verify_token"), verify_token) {
        return Err(WebhookError::InvalidVerifyToken);
    }

    let challenge = param("hub.challenge");

    if challenge.is_empty() {
        return Err(WebhookError::InvalidVerifyRequest("hub.challenge is missing"));
    }

    Ok(challenge.to_owned())
}

/// Check the `X-Hub-Signature-256` header (`sha256=<hex>`) against an HMAC-SHA256 of `body` keyed
/// with `app_secret`, in constant time.
///
/// `body` must be the raw request bytes exactly as received, before any decoding. `signature` is
/// the header value; pass `""` when the header is absent.
///
/// # Errors
///
/// [`WebhookError::MissingAppSecret`] for an empty secret, [`WebhookError::InvalidSignature`] for a
/// missing, malformed or wrong signature.
pub fn verify_signature(body: &[u8], signature: &str, app_secret: &str) -> Result<(), WebhookError> {
    if app_secret.is_empty() {
        return Err(WebhookError::MissingAppSecret);
    }

    let signature = signature.trim();

    if signature.is_empty() {
        return Err(WebhookError::InvalidSignature(
            "the X-Hub-Signature-256 header is missing",
        ));
    }

    let digest = signature
        .strip_prefix("sha256=")
        .ok_or(WebhookError::InvalidSignature("the header must start with sha256="))?;
    let expected = decode_hex(digest).ok_or(WebhookError::InvalidSignature("the header is not hexadecimal"))?;

    let mut mac = Hmac::<Sha256>::new_from_slice(app_secret.as_bytes())
        .map_err(|_| WebhookError::InvalidSignature("the app secret cannot key an HMAC"))?;
    mac.update(body);

    mac.verify_slice(&expected)
        .map_err(|_| WebhookError::InvalidSignature("the signature does not match the body"))
}

/// Decode a notification body. Verify the signature first, with [`verify_signature`] on the same
/// bytes. Unknown fields are ignored, so new Meta fields never break parsing.
///
/// # Errors
///
/// [`WebhookError::InvalidPayload`] when the body is not a JSON notification.
pub fn parse_webhook(body: &[u8]) -> Result<Webhook, WebhookError> {
    serde_json::from_slice(body).map_err(|error| WebhookError::InvalidPayload(error.to_string()))
}

/// The secrets and limits of a webhook endpoint.
#[derive(Clone, PartialEq, Eq)]
pub struct WebhookConfig {
    /// The string you typed as the verify token in the Meta app dashboard
    /// (`WHATSAPP_VERIFY_TOKEN`). Required for the `GET` handshake.
    pub verify_token: String,
    /// The app secret of the Meta app (`WHATSAPP_APP_SECRET`). It signs every notification.
    /// Required for `POST`.
    pub app_secret: String,
    /// The largest body [`receive`](Self::receive) accepts.
    pub max_body_bytes: usize,
}

impl Default for WebhookConfig {
    fn default() -> Self {
        Self {
            verify_token: String::new(),
            app_secret: String::new(),
            max_body_bytes: DEFAULT_MAX_WEBHOOK_BYTES,
        }
    }
}

impl fmt::Debug for WebhookConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookConfig")
            .field("verify_token", &mask(&self.verify_token))
            .field("app_secret", &mask(&self.app_secret))
            .field("max_body_bytes", &self.max_body_bytes)
            .finish()
    }
}

impl WebhookConfig {
    /// A configuration with both secrets and the default body limit.
    #[must_use]
    pub fn new(verify_token: impl Into<String>, app_secret: impl Into<String>) -> Self {
        Self {
            verify_token: verify_token.into(),
            app_secret: app_secret.into(),
            ..Self::default()
        }
    }

    /// Set the largest body [`receive`](Self::receive) accepts.
    #[must_use]
    pub fn max_body_bytes(mut self, bytes: usize) -> Self {
        self.max_body_bytes = bytes;
        self
    }

    /// [`verify_challenge`] with the configured verify token.
    ///
    /// # Errors
    ///
    /// See [`verify_challenge`].
    pub fn verify_challenge(&self, query: &str) -> Result<String, WebhookError> {
        verify_challenge(query, &self.verify_token)
    }

    /// Check the body size, verify the signature with the configured app secret and decode the
    /// notification.
    ///
    /// # Errors
    ///
    /// [`WebhookError::PayloadTooLarge`], then see [`verify_signature`] and [`parse_webhook`].
    pub fn receive(&self, body: &[u8], signature: &str) -> Result<Webhook, WebhookError> {
        if body.len() > self.max_body_bytes {
            return Err(WebhookError::PayloadTooLarge(self.max_body_bytes));
        }

        verify_signature(body, signature, &self.app_secret)?;

        parse_webhook(body)
    }
}

fn mask(secret: &str) -> &'static str {
    if secret.is_empty() { "<unset>" } else { "<redacted>" }
}

/// Compare two strings in constant time, whatever their lengths.
fn secure_equal(a: &str, b: &str) -> bool {
    Sha256::digest(a.as_bytes())
        .as_slice()
        .ct_eq(Sha256::digest(b.as_bytes()).as_slice())
        .into()
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.is_empty() || !hex.len().is_multiple_of(2) {
        return None;
    }

    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;

            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

fn unix_seconds(value: &str) -> Option<i64> {
    value.parse().ok()
}

/// A notification Meta posts to your webhook URL.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Webhook {
    /// `whatsapp_business_account`.
    pub object: String,
    /// One entry per WhatsApp Business Account.
    pub entry: Vec<WebhookEntry>,
}

impl Webhook {
    /// Every inbound message of the notification, in order, with the business phone number and
    /// the sender's profile name filled in.
    #[must_use]
    pub fn messages(&self) -> Vec<InboundMessage> {
        let mut out = Vec::new();

        for change in self.entry.iter().flat_map(|entry| &entry.changes) {
            let value = &change.value;
            let names: HashMap<&str, &str> = value
                .contacts
                .iter()
                .map(|contact| (contact.wa_id.as_str(), contact.profile.name.as_str()))
                .collect();

            for message in &value.messages {
                out.push(InboundMessage {
                    message: message.clone(),
                    phone_number_id: value.metadata.phone_number_id.clone(),
                    display_phone_number: value.metadata.display_phone_number.clone(),
                    contact_name: names
                        .get(message.from.as_str())
                        .filter(|name| !name.is_empty())
                        .map(|name| (*name).to_owned()),
                });
            }
        }

        out
    }

    /// Every delivery update of the notification, in order, with the business phone number filled
    /// in.
    #[must_use]
    pub fn statuses(&self) -> Vec<StatusUpdate> {
        self.entry
            .iter()
            .flat_map(|entry| &entry.changes)
            .flat_map(|change| {
                let value = &change.value;

                value.statuses.iter().map(|status| StatusUpdate {
                    status: status.clone(),
                    phone_number_id: value.metadata.phone_number_id.clone(),
                    display_phone_number: value.metadata.display_phone_number.clone(),
                })
            })
            .collect()
    }
}

/// One WhatsApp Business Account's part of a notification.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookEntry {
    /// The WhatsApp Business Account id.
    pub id: String,
    /// The changed fields.
    pub changes: Vec<WebhookChange>,
}

/// One changed field, usually `messages`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookChange {
    /// The subscribed webhook field, for example `messages`.
    pub field: String,
    /// The payload of the field.
    pub value: WebhookValue,
}

/// The payload of a change.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookValue {
    /// `whatsapp`.
    pub messaging_product: String,
    /// The business phone number that was addressed.
    pub metadata: WebhookMetadata,
    /// The profiles of the senders of [`messages`](Self::messages).
    pub contacts: Vec<WebhookContact>,
    /// Inbound messages from customers.
    pub messages: Vec<WebhookMessage>,
    /// Delivery updates for outbound messages.
    pub statuses: Vec<WebhookStatus>,
    /// Errors that concern the change as a whole.
    pub errors: Vec<NotificationError>,
}

/// The business phone number of a change.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookMetadata {
    /// The business number as shown, without a plus sign.
    pub display_phone_number: String,
    /// The id [`BotConfig::phone_number_id`](crate::BotConfig::phone_number_id) holds.
    pub phone_number_id: String,
}

/// The profile of a customer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookContact {
    /// The customer's WhatsApp id, which is their phone number.
    pub wa_id: String,
    /// The customer's profile.
    pub profile: ContactProfile,
}

/// The profile of a customer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContactProfile {
    /// The customer's WhatsApp profile name.
    pub name: String,
}

/// One inbound message. [`kind`](Self::kind) says which content field is set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookMessage {
    /// The message id, for example `wamid.HBgM...`. Pass it to
    /// [`WhatsappBot::mark_as_read`](crate::WhatsappBot::mark_as_read).
    pub id: String,
    /// The sender's WhatsApp id (phone number).
    pub from: String,
    /// Unix seconds as Meta sends them; see [`unix_timestamp`](Self::unix_timestamp).
    pub timestamp: String,
    /// `text`, `image`, `document`, `audio`, `video`, `sticker`, `location`, `button`,
    /// `interactive`, `reaction`, `order`, `contacts`, `system`, `unsupported`, and so on.
    #[serde(rename = "type")]
    pub kind: String,
    /// Set when the type is `text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<TextContent>,
    /// Set when the type is `image`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<MediaContent>,
    /// Set when the type is `document`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<MediaContent>,
    /// Set when the type is `audio`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<MediaContent>,
    /// Set when the type is `video`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video: Option<MediaContent>,
    /// Set when the type is `sticker`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticker: Option<MediaContent>,
    /// Set when the type is `location`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<LocationContent>,
    /// Set when the type is `button` (a quick reply button of a template).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button: Option<ButtonContent>,
    /// Set when the type is `interactive` (a reply to a button or list message).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interactive: Option<InteractiveContent>,
    /// Set when the type is `reaction`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reaction: Option<ReactionContent>,
    /// Set when the message replies to or forwards another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<MessageContext>,
    /// Set when the type is `unsupported`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<NotificationError>,
}

impl WebhookMessage {
    /// [`timestamp`](Self::timestamp) as Unix seconds, or `None` when it is not a number.
    #[must_use]
    pub fn unix_timestamp(&self) -> Option<i64> {
        unix_seconds(&self.timestamp)
    }

    /// The text a person wrote or chose: the text body, a button text, an interactive reply title
    /// or a media caption. Empty otherwise.
    #[must_use]
    pub fn content(&self) -> &str {
        if let Some(text) = &self.text {
            return &text.body;
        }

        if let Some(button) = &self.button {
            return &button.text;
        }

        if let Some(reply) = self
            .interactive
            .as_ref()
            .and_then(|interactive| interactive.button_reply.as_ref().or(interactive.list_reply.as_ref()))
        {
            return &reply.title;
        }

        [&self.image, &self.document, &self.video]
            .into_iter()
            .find_map(Option::as_ref)
            .map_or("", |media| media.caption.as_str())
    }

    /// The media of an image, document, audio, video or sticker message. Download it by its id
    /// through the Graph API.
    #[must_use]
    pub fn media(&self) -> Option<&MediaContent> {
        [&self.image, &self.document, &self.audio, &self.video, &self.sticker]
            .into_iter()
            .find_map(Option::as_ref)
    }
}

/// The body of a text message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextContent {
    /// The message text.
    pub body: String,
}

/// An image, document, audio, video or sticker.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaContent {
    /// The media id, used to look up and download the file.
    pub id: String,
    /// The media type, for example `image/jpeg`.
    pub mime_type: String,
    /// The checksum of the file.
    pub sha256: String,
    /// The caption of an image, document or video.
    pub caption: String,
    /// The name of a document.
    pub filename: String,
    /// `true` for a voice note (audio).
    pub voice: bool,
    /// `true` for an animated sticker.
    pub animated: bool,
}

/// A shared location.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocationContent {
    /// Latitude in degrees.
    pub latitude: f64,
    /// Longitude in degrees.
    pub longitude: f64,
    /// The place name, when given.
    pub name: String,
    /// The place address, when given.
    pub address: String,
}

/// A tap on a quick reply button of a template message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ButtonContent {
    /// The payload the template defined for the button.
    pub payload: String,
    /// The button label.
    pub text: String,
}

/// A reply to an interactive (button or list) message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InteractiveContent {
    /// `button_reply` or `list_reply`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Set for a reply button tap.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub button_reply: Option<InteractiveReply>,
    /// Set for a list row choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_reply: Option<InteractiveReply>,
}

/// The button or list row the customer chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InteractiveReply {
    /// The id you gave the button or row.
    pub id: String,
    /// Its label.
    pub title: String,
    /// The row description (list replies only).
    pub description: String,
}

/// An emoji reaction to a message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReactionContent {
    /// The id of the message reacted to.
    pub message_id: String,
    /// The emoji; empty when the reaction was removed.
    pub emoji: String,
}

/// Links a message to another one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageContext {
    /// The id of the message replied to.
    pub id: String,
    /// The sender of that message.
    pub from: String,
    /// `true` for a forwarded message.
    pub forwarded: bool,
    /// `true` for a message forwarded many times.
    pub frequently_forwarded: bool,
}

/// A delivery update for a message you sent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebhookStatus {
    /// The id of the sent message (`messages[0].id` of the send answer).
    pub id: String,
    /// [`STATUS_SENT`], [`STATUS_DELIVERED`], [`STATUS_READ`] or [`STATUS_FAILED`].
    pub status: String,
    /// Unix seconds as Meta sends them; see [`unix_timestamp`](Self::unix_timestamp).
    pub timestamp: String,
    /// The recipient's WhatsApp id (phone number).
    pub recipient_id: String,
    /// The billing conversation, when Meta sends it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<Conversation>,
    /// The pricing information, when Meta sends it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing: Option<Pricing>,
    /// Explains a failed status.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<NotificationError>,
}

impl WebhookStatus {
    /// [`timestamp`](Self::timestamp) as Unix seconds, or `None` when it is not a number.
    #[must_use]
    pub fn unix_timestamp(&self) -> Option<i64> {
        unix_seconds(&self.timestamp)
    }
}

/// The conversation a status belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conversation {
    /// The conversation id.
    pub id: String,
    /// Unix seconds when the window ends, when sent.
    pub expiration_timestamp: String,
    /// The conversation category.
    pub origin: ConversationOrigin,
}

/// The category of a conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationOrigin {
    /// For example `service` or `marketing`.
    #[serde(rename = "type")]
    pub kind: String,
}

/// The pricing information of a status.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pricing {
    /// `true` when the message is charged.
    pub billable: bool,
    /// For example `CBP` or `PMP`.
    pub pricing_model: String,
    /// For example `service` or `marketing`.
    pub category: String,
    /// The pricing type, for example `regular` or `free_customer_service`.
    #[serde(rename = "type")]
    pub kind: String,
}

/// An error object of a notification (a failed status, an unsupported message or a change). Its
/// codes are the codes of [`ApiError`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationError {
    /// Meta's error code.
    pub code: i64,
    /// The short error title.
    pub title: String,
    /// The error message, when Meta sends one.
    pub message: String,
    /// The error documentation, when sent.
    pub href: String,
    /// The details.
    pub error_data: ErrorData,
}

/// The details of a [`NotificationError`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ErrorData {
    /// The long error description.
    pub details: String,
}

impl NotificationError {
    /// The error as an [`ApiError`], so the `is_*` helpers work on it. The description is the
    /// message, else the details, else the title.
    #[must_use]
    pub fn api_error(&self) -> ApiError {
        let description = [&self.message, &self.error_data.details, &self.title]
            .into_iter()
            .find(|text| !text.is_empty())
            .map_or("", String::as_str);

        ApiError::new(description, self.code)
    }
}

/// A [`WebhookMessage`] together with the context of the change it came in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InboundMessage {
    /// The message.
    pub message: WebhookMessage,
    /// The business phone number id that received it.
    pub phone_number_id: String,
    /// That number as shown.
    pub display_phone_number: String,
    /// The sender's profile name, when known.
    pub contact_name: Option<String>,
}

/// A [`WebhookStatus`] together with the context of the change it came in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StatusUpdate {
    /// The delivery update.
    pub status: WebhookStatus,
    /// The business phone number id the message was sent from.
    pub phone_number_id: String,
    /// That number as shown.
    pub display_phone_number: String,
}

impl StatusUpdate {
    /// The first error of a failed status as an [`ApiError`]. Meta's error codes match the ones
    /// the send methods return.
    #[must_use]
    pub fn error(&self) -> Option<ApiError> {
        self.status.errors.first().map(NotificationError::api_error)
    }
}
