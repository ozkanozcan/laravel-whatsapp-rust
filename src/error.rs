//! Typed errors, mirroring the PHP package's `WhatsappApiException` and `WhatsappChannelException`.

use crate::messages;

/// Result type used across the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while talking to WhatsApp.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Meta answered with an `error` object or a non-2xx status.
    #[error(transparent)]
    Api(#[from] ApiError),
    /// The channel or client is not configured correctly.
    #[error(transparent)]
    Channel(#[from] ChannelError),
    /// The request never produced a Meta answer (connection, timeout, TLS, invalid body).
    ///
    /// The request URL is stripped from the error so it can never leak details of the request.
    #[error("WhatsApp request failed: {0}")]
    Http(#[source] reqwest::Error),
    /// The HTTP client could not be built, for example because of an invalid proxy URL, or a
    /// required argument is missing (a blank message id for `mark_as_read`).
    #[error("Invalid WhatsApp client configuration: {0}")]
    Config(String),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error.without_url())
    }
}

impl Error {
    /// The Meta error code when this is an [`ApiError`].
    #[must_use]
    pub fn whatsapp_error_code(&self) -> Option<i64> {
        match self {
            Self::Api(error) => Some(error.code()),
            _ => None,
        }
    }
}

/// An error answered by the WhatsApp Cloud API (`WhatsappApiException`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("WhatsApp API Error [{code}]: {description}")]
pub struct ApiError {
    code: i64,
    description: String,
    sub_code: Option<i64>,
    http_status: Option<u16>,
}

impl ApiError {
    /// Create an API error from a Meta error code and description.
    #[must_use]
    pub fn new(description: impl Into<String>, code: i64) -> Self {
        Self {
            code,
            description: description.into(),
            sub_code: None,
            http_status: None,
        }
    }

    /// Attach Meta's `error_subcode`.
    #[must_use]
    pub fn with_sub_code(mut self, sub_code: i64) -> Self {
        self.sub_code = Some(sub_code);
        self
    }

    /// Attach the HTTP status of the answer.
    #[must_use]
    pub fn with_http_status(mut self, status: u16) -> Self {
        self.http_status = Some(status);
        self
    }

    /// The Meta `error.code` (or the HTTP status when Meta sent none).
    #[must_use]
    pub fn code(&self) -> i64 {
        self.code
    }

    /// The Meta `error.message`.
    #[must_use]
    pub fn description(&self) -> &str {
        &self.description
    }

    /// The Meta `error.error_subcode`, when present.
    #[must_use]
    pub fn sub_code(&self) -> Option<i64> {
        self.sub_code
    }

    /// The HTTP status of the answer, when this error came from a response.
    #[must_use]
    pub fn http_status(&self) -> Option<u16> {
        self.http_status
    }

    /// Too many requests: HTTP 429 or Meta's throttling codes 130429 (throughput), 80007 (account
    /// rate limit) and 4 (app rate limit).
    #[must_use]
    pub fn is_rate_limit(&self) -> bool {
        matches!(self.code, 429 | 130_429 | 80_007 | 4) || self.http_status == Some(429)
    }

    /// Invalid or expired access token: HTTP 401 or Meta's OAuth error code 190.
    #[must_use]
    pub fn is_invalid_token(&self) -> bool {
        matches!(self.code, 401 | 190) || self.http_status == Some(401)
    }

    /// The recipient number was rejected as invalid (131009, invalid parameter value).
    #[must_use]
    pub fn is_invalid_phone_number(&self) -> bool {
        self.code == 131_009
    }

    /// The recipient could not be reached on WhatsApp (131026, message undeliverable).
    #[must_use]
    pub fn is_phone_number_not_on_whatsapp(&self) -> bool {
        self.code == 131_026
    }

    /// The recipient is not on the allowed list of a test number (131030).
    #[must_use]
    pub fn is_recipient_not_allowed(&self) -> bool {
        self.code == 131_030
    }

    /// More than 24 hours since the recipient last wrote: use a template (131047).
    #[must_use]
    pub fn is_outside_message_window(&self) -> bool {
        self.code == 131_047
    }
}

/// A configuration or routing error raised before WhatsApp is called (`WhatsappChannelException`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    /// The notifiable type cannot receive WhatsApp notifications.
    #[error("Notifiable [{0}] does not implement Receives<Whatsapp>.")]
    InvalidNotifiable(String),
    /// No recipient: not on the message, not from the notifiable, not in the configuration.
    #[error("{}", messages::MISSING_RECIPIENT)]
    MissingRecipient,
    /// No access token is configured.
    #[error("{}", messages::MISSING_TOKEN)]
    MissingToken,
    /// No phone number id is configured.
    #[error("{}", messages::MISSING_PHONE_ID)]
    MissingPhoneNumberId,
}

impl ChannelError {
    /// Factory kept for parity with `WhatsappChannelException::invalidNotifiable()`.
    #[must_use]
    pub fn invalid_notifiable(type_name: impl Into<String>) -> Self {
        Self::InvalidNotifiable(type_name.into())
    }

    /// Factory kept for parity with `WhatsappChannelException::missingRecipient()`.
    #[must_use]
    pub fn missing_recipient() -> Self {
        Self::MissingRecipient
    }

    /// Factory kept for parity with `WhatsappChannelException::missingToken()`.
    #[must_use]
    pub fn missing_token() -> Self {
        Self::MissingToken
    }

    /// Factory kept for parity with `WhatsappChannelException::missingPhoneNumberId()`.
    #[must_use]
    pub fn missing_phone_number_id() -> Self {
        Self::MissingPhoneNumberId
    }
}
