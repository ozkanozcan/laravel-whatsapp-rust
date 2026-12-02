use std::fmt;

use ::laravel::config::Section;
use ::laravel::time::ExactDuration;

use crate::bot::BotConfig;

/// The `whatsapp` configuration section, read from the environment (`config/whatsapp.php`).
///
/// Override single fields in `src/app.rs` with
/// `config.section_mut::<WhatsappConfig>().logging = true`.
#[derive(Clone, Section)]
pub struct WhatsappConfig {
    /// Phone Number ID from Meta (API Setup), not the phone number itself.
    #[env("WHATSAPP_PHONE_NUMBER_ID")]
    pub phone_number_id: String,
    /// System User or temporary access token.
    #[env("WHATSAPP_ACCESS_TOKEN")]
    pub access_token: String,
    /// Default recipient in E.164 format, used when no route is set.
    #[env("WHATSAPP_TO")]
    pub to: Option<String>,
    /// Graph API base URL with version, for proxies, newer versions and tests.
    #[env("WHATSAPP_API_URL", default = "https://graph.facebook.com/v27.0")]
    pub api_url: String,
    /// Request timeout.
    #[env("WHATSAPP_TIMEOUT", seconds, default = 30)]
    pub timeout: ExactDuration,
    /// Connect timeout.
    #[env("WHATSAPP_CONNECT_TIMEOUT", seconds, default = 10)]
    pub connect_timeout: ExactDuration,
    /// How many times to retry on a rate limit.
    #[env("WHATSAPP_RETRY_TIMES", default = 3)]
    pub retry_times: u32,
    /// Milliseconds to wait between retries.
    #[env("WHATSAPP_RETRY_SLEEP_MS", default = 1000)]
    pub retry_sleep_ms: u64,
    /// Optional proxy URL.
    #[env("WHATSAPP_PROXY")]
    pub proxy: Option<String>,
    /// Emit a debug log line for every sent message.
    #[env("WHATSAPP_LOGGING", default = false)]
    pub logging: bool,
}

impl fmt::Debug for WhatsappConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WhatsappConfig")
            .field("phone_number_id", &self.phone_number_id)
            .field(
                "access_token",
                &if self.access_token.is_empty() {
                    "<unset>"
                } else {
                    "<redacted>"
                },
            )
            .field("to", &self.to)
            .field("api_url", &self.api_url)
            .finish_non_exhaustive()
    }
}

impl WhatsappConfig {
    /// The framework-independent client settings for this section.
    #[must_use]
    pub fn bot_config(&self) -> BotConfig {
        BotConfig {
            phone_number_id: self.phone_number_id.clone(),
            access_token: self.access_token.clone(),
            to: self.to.clone().filter(|to| !to.trim().is_empty()),
            api_url: self.api_url.clone(),
            timeout: self.timeout.into(),
            connect_timeout: self.connect_timeout.into(),
            retry_times: self.retry_times,
            retry_sleep: std::time::Duration::from_millis(self.retry_sleep_ms),
            proxy: self.proxy.clone().filter(|proxy| !proxy.is_empty()),
            logging: self.logging,
        }
    }
}
