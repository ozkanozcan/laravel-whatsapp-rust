//! Sends a WhatsApp notification through the `whatsapp` channel.
//!
//! ```shell
//! WHATSAPP_PHONE_NUMBER_ID=123456789012345 WHATSAPP_ACCESS_TOKEN=EAAx... \
//!   WHATSAPP_TO=+905551234567 cargo run --example notification
//! ```
//!
//! In a real application the provider is registered in `src/app.rs` and notifications are sent
//! from handlers or jobs; this example boots a minimal application and sends one directly.

use laravel::Application;
use laravel::notification;
use laravel::notification::Receives;
use laravel_whatsapp::{Whatsapp, WhatsappMessage, WhatsappServiceProvider};

/// A notifiable. Real applications usually implement `Receives<Whatsapp>` on their `User` model.
struct Customer {
    whatsapp_phone: Option<String>,
}

impl Receives<Whatsapp> for Customer {
    fn route(&self) -> Option<String> {
        self.whatsapp_phone.clone()
    }
}

struct OrderShipped {
    order_id: i64,
}

#[notification]
impl OrderShipped {
    #[via(Whatsapp)]
    fn whatsapp(&self, _customer: &Customer) -> WhatsappMessage {
        // Outside the 24-hour window use an approved template instead:
        // WhatsappMessage::new().template("order_shipped", "en", vec![...])
        WhatsappMessage::create(format!("*Order shipped!*\nOrder: #{}", self.order_id)).preview(false)
    }
}

#[tokio::main]
async fn main() -> laravel::Result<()> {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(WhatsappServiceProvider);
        })
        .create();

    // `Whatsapp::DEFAULT_ROUTE` sends to WHATSAPP_TO when no per-customer number is stored.
    let customer = Customer {
        whatsapp_phone: Some(Whatsapp::DEFAULT_ROUTE.to_owned()),
    };

    app.scope(async || notification::to(&customer).send(OrderShipped { order_id: 1234 }).await)
        .await?;

    println!("Notification sent.");

    Ok(())
}
