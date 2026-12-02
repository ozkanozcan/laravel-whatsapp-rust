//! The message builder (`WhatsappMessage`).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A fluent builder for a WhatsApp Cloud API message: free-form text, or an approved template.
///
/// ```
/// use laravel_whatsapp::WhatsappMessage;
///
/// let text = WhatsappMessage::create("Hello World!").to("+905551234567").preview(false);
///
/// let template = WhatsappMessage::new().template(
///     "order_shipped",
///     "tr",
///     vec![serde_json::json!({
///         "type": "body",
///         "parameters": [{ "type": "text", "text": "#1234" }],
///     })],
/// );
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhatsappMessage {
    text: Option<String>,
    to: Option<String>,
    preview_url: bool,
    template: Option<Template>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Template {
    name: String,
    language: String,
    components: Vec<Value>,
}

impl Default for WhatsappMessage {
    fn default() -> Self {
        Self::new()
    }
}

impl WhatsappMessage {
    /// An empty message (link previews on, like the PHP package).
    #[must_use]
    pub fn new() -> Self {
        Self {
            text: None,
            to: None,
            preview_url: true,
            template: None,
        }
    }

    /// A text message; an empty string leaves the text unset (`WhatsappMessage::create`).
    #[must_use]
    pub fn create(text: impl Into<String>) -> Self {
        let text = text.into();
        let message = Self::new();

        if text.is_empty() { message } else { message.text(text) }
    }

    /// Set the message text. Switches a template message back to text mode.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self.template = None;
        self
    }

    /// Alias for [`text`](Self::text).
    #[must_use]
    pub fn content(self, text: impl Into<String>) -> Self {
        self.text(text)
    }

    /// Override the recipient for this message, in E.164 format (`+905551234567`).
    #[must_use]
    pub fn to(mut self, phone_number: impl Into<String>) -> Self {
        self.to = Some(phone_number.into());
        self
    }

    /// Turn the link preview on or off. WhatsApp shows previews only when this is `true`.
    #[must_use]
    pub fn preview(mut self, enable: bool) -> Self {
        self.preview_url = enable;
        self
    }

    /// Switch to an approved template message.
    ///
    /// WhatsApp requires templates outside the 24-hour customer service window and for
    /// business-initiated conversations. `language` is the template's language code (`en`,
    /// `tr`, `en_US`); `components` are the header, body and button parameter objects.
    #[must_use]
    pub fn template(mut self, name: impl Into<String>, language: impl Into<String>, components: Vec<Value>) -> Self {
        self.template = Some(Template {
            name: name.into(),
            language: language.into(),
            components,
        });
        self
    }

    /// The recipient override, if any.
    #[must_use]
    pub fn get_to(&self) -> Option<&str> {
        self.to.as_deref()
    }

    /// The message text, if any.
    #[must_use]
    pub fn get_text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Whether link previews are enabled.
    #[must_use]
    pub fn get_preview(&self) -> bool {
        self.preview_url
    }

    /// Whether this is a template message.
    #[must_use]
    pub fn is_template(&self) -> bool {
        self.template.is_some()
    }

    /// The template name, when this is a template message.
    #[must_use]
    pub fn get_template_name(&self) -> Option<&str> {
        self.template.as_ref().map(|template| template.name.as_str())
    }

    /// Build the Cloud API payload (`toArray`).
    #[must_use]
    pub fn to_array(&self) -> Value {
        let mut payload = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
        });

        if let Some(to) = &self.to {
            payload["to"] = json!(to);
        }

        if let Some(template) = &self.template {
            payload["type"] = json!("template");
            payload["template"] = template_payload(&template.name, &template.language, &template.components);

            return payload;
        }

        payload["type"] = json!("text");
        payload["text"] = json!({
            "body": self.text.as_deref().unwrap_or_default(),
            "preview_url": self.preview_url,
        });

        payload
    }
}

/// The `template` object shared by [`WhatsappMessage`] and `WhatsappBot::send_template`.
pub(crate) fn template_payload(name: &str, language: &str, components: &[Value]) -> Value {
    let mut template = json!({
        "name": name,
        "language": { "code": language },
    });

    if !components.is_empty() {
        template["components"] = Value::Array(components.to_vec());
    }

    template
}

impl From<&str> for WhatsappMessage {
    /// A plain string is sent without a link preview, like the PHP bot does.
    fn from(text: &str) -> Self {
        Self::create(text).preview(false)
    }
}

impl From<String> for WhatsappMessage {
    fn from(text: String) -> Self {
        Self::create(text).preview(false)
    }
}
