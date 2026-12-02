//! User-facing strings.
//!
//! The PHP package ships `en` and `tr` translation files. Laravel Rust 0.1 has no translation
//! system, so every string lives here as a constant: the `en` set at module level, the `tr` set in
//! [`tr`]. Placeholders keep the PHP `:name` syntax. Where the PHP text mentions
//! `routeNotificationForWhatsapp()`, the Rust text names `Receives<Whatsapp>` instead.

/// `missing_token`.
pub const MISSING_TOKEN: &str = "WhatsApp access token is not configured. Set WHATSAPP_ACCESS_TOKEN in your .env file.";
/// `missing_phone_id`.
pub const MISSING_PHONE_ID: &str = "WhatsApp Phone Number ID is not configured. Set WHATSAPP_PHONE_NUMBER_ID in your .env file. You can find it in Meta Developers > Your App > WhatsApp > API Setup.";
/// `missing_recipient`.
pub const MISSING_RECIPIENT: &str = "No WhatsApp recipient phone number provided. Implement Receives<Whatsapp> on your notifiable or set WHATSAPP_TO in your .env file.";
/// `api_error`.
pub const API_ERROR: &str = "WhatsApp API Error [:code]: :description";
/// `rate_limit`.
pub const RATE_LIMIT: &str = "WhatsApp API rate limit reached. Please wait before sending more messages.";
/// `invalid_token`.
pub const INVALID_TOKEN: &str =
    "The WhatsApp access token is invalid or has expired. Generate a new token from Meta Business Manager.";
/// `invalid_phone_number`.
pub const INVALID_PHONE_NUMBER: &str = "The recipient phone number :number is not a valid WhatsApp number.";
/// `outside_window`.
pub const OUTSIDE_WINDOW: &str =
    "Message cannot be sent: the 24-hour customer service window has expired. Use a template message instead.";
/// `max_retries_reached`.
pub const MAX_RETRIES_REACHED: &str = "Max retry attempts reached when sending to WhatsApp API.";

/// `mark_as_read` was called without a message id.
pub const MISSING_MESSAGE_ID: &str = "A WhatsApp message id is required to mark a message as read.";

/// Description used when Meta sends none.
pub const UNKNOWN_API_ERROR: &str = "Unknown WhatsApp API error";

/// The Turkish (`tr`) strings.
pub mod tr {
    /// `missing_token`.
    pub const MISSING_TOKEN: &str =
        "WhatsApp erişim tokeni yapılandırılmamış. .env dosyanıza WHATSAPP_ACCESS_TOKEN ekleyin.";
    /// `missing_phone_id`.
    pub const MISSING_PHONE_ID: &str =
        "WhatsApp Telefon Numarası ID yapılandırılmamış. .env dosyanıza WHATSAPP_PHONE_NUMBER_ID ekleyin.";
    /// `missing_recipient`.
    pub const MISSING_RECIPIENT: &str = "WhatsApp alıcı telefon numarası belirtilmemiş. Bildirim alıcınızda Receives<Whatsapp> uygulayın veya .env dosyanıza WHATSAPP_TO ekleyin.";
    /// `api_error`.
    pub const API_ERROR: &str = "WhatsApp API Hatası [:code]: :description";
    /// `rate_limit`.
    pub const RATE_LIMIT: &str = "WhatsApp API hız limiti aşıldı. Lütfen daha fazla mesaj göndermeden önce bekleyin.";
    /// `invalid_token`.
    pub const INVALID_TOKEN: &str =
        "WhatsApp erişim tokeni geçersiz veya süresi dolmuş. Meta Business Manager üzerinden yeni bir token oluşturun.";
    /// `invalid_phone_number`.
    pub const INVALID_PHONE_NUMBER: &str = ":number numaralı alıcı geçerli bir WhatsApp numarası değil.";
    /// `outside_window`.
    pub const OUTSIDE_WINDOW: &str =
        "Mesaj gönderilemedi: 24 saatlik müşteri hizmet penceresi dolmuş. Bunun yerine bir şablon mesajı kullanın.";
    /// `max_retries_reached`.
    pub const MAX_RETRIES_REACHED: &str =
        "WhatsApp API'ye gönderim sırasında maksimum yeniden deneme sayısına ulaşıldı.";
    /// `mark_as_read` was called without a message id.
    pub const MISSING_MESSAGE_ID: &str = "Bir mesajı okundu olarak işaretlemek için WhatsApp mesaj id'si gerekli.";
}
