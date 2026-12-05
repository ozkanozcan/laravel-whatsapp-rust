//! The WhatsApp Business Cloud API client (`WhatsappBot`).

use std::fmt;
use std::sync::Once;
use std::time::Duration;

use serde_json::{Value, json};

use crate::error::{ApiError, ChannelError, Error, Result};
use crate::message::{WhatsappMessage, template_payload};
use crate::messages;

/// The public Graph API base URL, including the version (without the phone number id).
pub const DEFAULT_API_URL: &str = "https://graph.facebook.com/v27.0";

/// Settings of a [`WhatsappBot`]; the equivalent of `config/whatsapp.php`.
#[derive(Clone)]
pub struct BotConfig {
    /// Phone Number ID from the Meta dashboard, not the phone number (`WHATSAPP_PHONE_NUMBER_ID`).
    pub phone_number_id: String,
    /// System User or temporary access token (`WHATSAPP_ACCESS_TOKEN`).
    pub access_token: String,
    /// Default recipient used by the channel and `whatsapp:test` (`WHATSAPP_TO`).
    pub to: Option<String>,
    /// Graph API base URL with version, overridable for proxies and tests (`WHATSAPP_API_URL`).
    pub api_url: String,
    /// Total request timeout (`WHATSAPP_TIMEOUT`).
    pub timeout: Duration,
    /// Connect timeout (`WHATSAPP_CONNECT_TIMEOUT`).
    pub connect_timeout: Duration,
    /// How many times to retry a rate-limited request (`WHATSAPP_RETRY_TIMES`).
    pub retry_times: u32,
    /// Wait between retries (`WHATSAPP_RETRY_SLEEP_MS`).
    pub retry_sleep: Duration,
    /// Optional proxy URL (`WHATSAPP_PROXY`).
    pub proxy: Option<String>,
    /// Emit a `tracing` debug event for every sent message (`WHATSAPP_LOGGING`).
    pub logging: bool,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            phone_number_id: String::new(),
            access_token: String::new(),
            to: None,
            api_url: DEFAULT_API_URL.to_owned(),
            timeout: Duration::from_secs(30),
            connect_timeout: Duration::from_secs(10),
            retry_times: 3,
            retry_sleep: Duration::from_millis(1000),
            proxy: None,
            logging: false,
        }
    }
}

impl fmt::Debug for BotConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = if self.access_token.is_empty() {
            "<unset>"
        } else {
            "<redacted>"
        };

        f.debug_struct("BotConfig")
            .field("phone_number_id", &self.phone_number_id)
            .field("access_token", &token)
            .field("to", &self.to)
            .field("api_url", &self.api_url)
            .field("timeout", &self.timeout)
            .field("connect_timeout", &self.connect_timeout)
            .field("retry_times", &self.retry_times)
            .field("retry_sleep", &self.retry_sleep)
            .field("proxy", &self.proxy.as_ref().map(|_| "<redacted>"))
            .field("logging", &self.logging)
            .finish()
    }
}

impl BotConfig {
    /// A configuration with the given credentials and the PHP package's defaults.
    #[must_use]
    pub fn new(phone_number_id: impl Into<String>, access_token: impl Into<String>) -> Self {
        Self {
            phone_number_id: phone_number_id.into(),
            access_token: access_token.into(),
            ..Self::default()
        }
    }

    /// Set the default recipient.
    #[must_use]
    pub fn to(mut self, phone_number: impl Into<String>) -> Self {
        self.to = Some(phone_number.into());
        self
    }

    /// Set the API base URL, with version and without the phone number id.
    #[must_use]
    pub fn api_url(mut self, url: impl Into<String>) -> Self {
        self.api_url = url.into();
        self
    }

    /// Set the retry policy for rate-limited answers.
    #[must_use]
    pub fn retry(mut self, times: u32, sleep: Duration) -> Self {
        self.retry_times = times;
        self.retry_sleep = sleep;
        self
    }

    /// Set the total and connect timeouts.
    #[must_use]
    pub fn timeouts(mut self, timeout: Duration, connect_timeout: Duration) -> Self {
        self.timeout = timeout;
        self.connect_timeout = connect_timeout;
        self
    }

    /// Route requests through a proxy.
    #[must_use]
    pub fn proxy(mut self, url: impl Into<String>) -> Self {
        self.proxy = Some(url.into());
        self
    }

    /// Turn the debug event on or off.
    #[must_use]
    pub fn logging(mut self, enabled: bool) -> Self {
        self.logging = enabled;
        self
    }
}

/// An async client for the WhatsApp Business Cloud API.
///
/// Cloning is cheap and shares the connection pool. Every send method returns Meta's JSON
/// answer, for example `{"messages": [{"id": "wamid..."}]}`.
#[derive(Clone)]
pub struct WhatsappBot {
    config: BotConfig,
    client: reqwest::Client,
}

impl fmt::Debug for WhatsappBot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhatsappBot")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl WhatsappBot {
    /// Build a client from the given settings.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Config`] when the HTTP client cannot be built, for example because the
    /// proxy URL is invalid.
    pub fn new(mut config: BotConfig) -> Result<Self> {
        install_tls_provider();

        config.api_url = config.api_url.trim_end_matches('/').to_owned();

        let mut builder = reqwest::Client::builder()
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout);

        if let Some(proxy) = config.proxy.as_deref().filter(|proxy| !proxy.is_empty()) {
            let proxy = reqwest::Proxy::all(proxy).map_err(|error| Error::Config(error.without_url().to_string()))?;
            builder = builder.proxy(proxy);
        }

        let client = builder
            .build()
            .map_err(|error| Error::Config(error.without_url().to_string()))?;

        Ok(Self { config, client })
    }

    /// The settings this client was built with.
    #[must_use]
    pub fn config(&self) -> &BotConfig {
        &self.config
    }

    /// Send a text or template message to a phone number in E.164 format.
    ///
    /// Accepts a plain `&str`/`String` (sent without link preview) or a [`WhatsappMessage`].
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingToken`] / [`ChannelError::MissingPhoneNumberId`] when not
    /// configured, [`Error::Api`] when Meta refuses the message, [`Error::Http`] when it cannot be
    /// reached.
    pub async fn send_message(&self, to: &str, message: impl Into<WhatsappMessage>) -> Result<Value> {
        self.ensure_credentials()?;

        let message = message.into();
        let mut payload = message.to_array();

        payload["to"] = json!(to);

        if self.config.logging {
            tracing::debug!(
                to,
                kind = payload["type"].as_str().unwrap_or("text"),
                body = message.get_text().or(message.get_template_name()).unwrap_or_default(),
                "[LaravelWhatsapp] Sending message"
            );
        }

        self.post_message(payload).await
    }

    /// Resolve the recipient and send, the way the notification channel does.
    ///
    /// The recipient is the message's own [`to`](WhatsappMessage::to) override, else `route` (when
    /// not empty), else the configured `WHATSAPP_TO`.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingRecipient`] when no recipient can be resolved, otherwise see
    /// [`send_message`](Self::send_message).
    pub async fn deliver(&self, route: Option<&str>, message: WhatsappMessage) -> Result<Value> {
        let to = self.resolve_recipient(route, &message)?;

        self.send_message(&to, message).await
    }

    /// Message override, then `route`, then the configured default recipient.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingRecipient`] when none of them is set.
    pub fn resolve_recipient(&self, route: Option<&str>, message: &WhatsappMessage) -> Result<String> {
        let usable = |value: &str| (!value.trim().is_empty()).then(|| value.trim().to_owned());

        message
            .get_to()
            .and_then(usable)
            .or_else(|| route.and_then(usable))
            .or_else(|| self.config.to.as_deref().and_then(usable))
            .ok_or_else(|| ChannelError::MissingRecipient.into())
    }

    /// Send an approved template message.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_template(&self, to: &str, name: &str, language: &str, components: Vec<Value>) -> Result<Value> {
        self.ensure_credentials()?;

        if self.config.logging {
            tracing::debug!(
                to,
                template = name,
                language,
                "[LaravelWhatsapp] Sending template message"
            );
        }

        self.post_message(json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": to,
            "type": "template",
            "template": template_payload(name, language, &components),
        }))
        .await
    }

    /// Send an image by public HTTPS URL, with an optional caption.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_image(&self, to: &str, image_url: &str, caption: Option<&str>) -> Result<Value> {
        self.send_media(to, "image", image_url, caption, None).await
    }

    /// Send a document by public HTTPS URL, with an optional caption and file name.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_document(
        &self,
        to: &str,
        document_url: &str,
        caption: Option<&str>,
        filename: Option<&str>,
    ) -> Result<Value> {
        self.send_media(to, "document", document_url, caption, filename).await
    }

    /// Send an audio file by public HTTPS URL (WhatsApp audio has no caption).
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_audio(&self, to: &str, audio_url: &str) -> Result<Value> {
        self.send_media(to, "audio", audio_url, None, None).await
    }

    /// Send a video by public HTTPS URL, with an optional caption.
    ///
    /// # Errors
    ///
    /// See [`send_message`](Self::send_message).
    pub async fn send_video(&self, to: &str, video_url: &str, caption: Option<&str>) -> Result<Value> {
        self.send_media(to, "video", video_url, caption, None).await
    }

    /// Mark an inbound message as read, which shows the blue ticks to the customer.
    ///
    /// `message_id` is [`WebhookMessage::id`](crate::webhook::WebhookMessage::id), for example
    /// `wamid.HBgM...`. Returns Meta's answer, `{"success": true}`.
    ///
    /// # Errors
    ///
    /// [`Error::Config`] for a blank message id, otherwise see [`send_message`](Self::send_message).
    pub async fn mark_as_read(&self, message_id: &str) -> Result<Value> {
        self.ensure_credentials()?;

        let message_id = message_id.trim();

        if message_id.is_empty() {
            return Err(Error::Config(messages::MISSING_MESSAGE_ID.to_owned()));
        }

        if self.config.logging {
            tracing::debug!(message_id, "[LaravelWhatsapp] Marking message as read");
        }

        self.post_message(json!({
            "messaging_product": "whatsapp",
            "status": "read",
            "message_id": message_id,
        }))
        .await
    }

    /// Make a raw request to any Graph API URL (`request`).
    ///
    /// `method` is `GET` (the payload becomes the query string) or anything else for a JSON
    /// `POST`. Rate-limited answers (HTTP 429, error 130429) are retried up to `retry_times`.
    ///
    /// # Errors
    ///
    /// [`ChannelError::MissingToken`] without a token, [`Error::Api`] for Meta errors,
    /// [`Error::Http`] for transport failures.
    pub async fn request(&self, method: &str, endpoint: &str, payload: Value) -> Result<Value> {
        if self.config.access_token.is_empty() {
            return Err(ChannelError::MissingToken.into());
        }

        for attempt in 0..=self.config.retry_times {
            let builder = if method.eq_ignore_ascii_case("GET") {
                let mut url = reqwest::Url::parse(endpoint)
                    .map_err(|error| Error::Config(format!("Invalid WhatsApp endpoint URL: {error}")))?;

                if let Some(object) = payload.as_object().filter(|object| !object.is_empty()) {
                    let mut pairs = url.query_pairs_mut();

                    for (key, value) in object {
                        pairs.append_pair(key, &value.as_str().map_or_else(|| value.to_string(), str::to_owned));
                    }
                }

                self.client.get(url)
            } else {
                self.client.post(endpoint).json(&payload)
            };

            let response = builder.bearer_auth(&self.config.access_token).send().await?;
            let status = response.status();
            let bytes = response.bytes().await?;
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

            if status.is_success() && body.get("error").is_none() {
                return Ok(body);
            }

            let error = body.get("error");
            let code = error
                .and_then(|error| error.get("code"))
                .and_then(Value::as_i64)
                .unwrap_or_else(|| i64::from(status.as_u16()));
            let description = error
                .and_then(|error| error.get("message"))
                .and_then(Value::as_str)
                .unwrap_or(messages::UNKNOWN_API_ERROR);
            let description = description.replace(&self.config.access_token, "[REDACTED]");
            let mut api_error = ApiError::new(description, code).with_http_status(status.as_u16());

            if let Some(sub_code) = error
                .and_then(|error| error.get("error_subcode"))
                .and_then(Value::as_i64)
            {
                api_error = api_error.with_sub_code(sub_code);
            }

            if (matches!(code, 429 | 130_429) || status.as_u16() == 429) && attempt < self.config.retry_times {
                tracing::debug!(attempt, "[LaravelWhatsapp] Rate limited, retrying");

                tokio::time::sleep(self.config.retry_sleep).await;

                continue;
            }

            return Err(api_error.into());
        }

        Err(ApiError::new(messages::MAX_RETRIES_REACHED, 429).into())
    }

    async fn send_media(
        &self,
        to: &str,
        kind: &str,
        link: &str,
        caption: Option<&str>,
        filename: Option<&str>,
    ) -> Result<Value> {
        self.ensure_credentials()?;

        let mut media = json!({ "link": link });

        if let Some(caption) = caption.filter(|caption| !caption.is_empty()) {
            media["caption"] = json!(caption);
        }

        if let Some(filename) = filename.filter(|filename| !filename.is_empty()) {
            media["filename"] = json!(filename);
        }

        let mut payload = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": to,
            "type": kind,
        });

        payload[kind] = media;

        self.post_message(payload).await
    }

    async fn post_message(&self, payload: Value) -> Result<Value> {
        self.request("POST", &self.messages_endpoint(), payload).await
    }

    fn messages_endpoint(&self) -> String {
        format!("{}/{}/messages", self.config.api_url, self.config.phone_number_id)
    }

    fn ensure_credentials(&self) -> Result<()> {
        if self.config.access_token.is_empty() {
            return Err(ChannelError::MissingToken.into());
        }

        if self.config.phone_number_id.is_empty() {
            return Err(ChannelError::MissingPhoneNumberId.into());
        }

        Ok(())
    }
}

fn install_tls_provider() {
    static INSTALL: Once = Once::new();

    // reqwest is built without a crypto provider and panics building any client without one, so
    // install ring unless the application already chose a provider.
    INSTALL.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            // rustls deprecates the ring provider (no post-quantum key exchange), but the
            // alternative compiles aws-lc's C sources, which laravel-rust avoids too.
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });
}
