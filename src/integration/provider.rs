use ::laravel::config::{Config, Env};
use ::laravel::container::Registrar;
use ::laravel::foundation::ServiceProvider;

use crate::bot::WhatsappBot;
use crate::integration::config::WhatsappConfig;

/// Registers the `whatsapp` config section, the [`WhatsappBot`] singleton and `whatsapp:test`.
///
/// ```ignore
/// Application::configure().with_providers(|providers| {
///     providers.add(laravel_whatsapp::WhatsappServiceProvider);
/// })
/// ```
///
/// Resolve the bot anywhere with `laravel::resolve::<WhatsappBot>().await?` or `Inject<WhatsappBot>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct WhatsappServiceProvider;

impl ServiceProvider for WhatsappServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app| {
            let settings = app.config().section::<WhatsappConfig>();

            Ok(WhatsappBot::new(settings.bot_config())?)
        });

        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
