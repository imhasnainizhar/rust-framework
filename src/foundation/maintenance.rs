//! The `down` and `up` commands, which turn maintenance mode on and off.

use laravel_http::http::middleware::Maintenance;

use super::Application;
use crate::ErrorContext as _;
use crate::console::{Console, clap};

/// Put the application into maintenance mode.
#[derive(clap::Parser)]
#[command(name = "down")]
pub(super) struct Down {
    /// The path that lets a browser through while the application is down, as in `/my-secret`.
    #[arg(long, conflicts_with = "with_secret")]
    secret: Option<String>,
    /// Generate the secret, and print the URL that uses it.
    #[arg(long)]
    with_secret: bool,
    /// Redirect every request to this path.
    #[arg(long, value_name = "PATH")]
    redirect: Option<String>,
    /// The seconds for the `Retry-After` header.
    #[arg(long, value_name = "SECONDS")]
    retry: Option<u64>,
    /// The seconds for the `Refresh` header.
    #[arg(long, value_name = "SECONDS")]
    refresh: Option<u64>,
    /// The status of the response, from 400 to 599.
    #[arg(long, default_value_t = 503, value_name = "CODE", value_parser = clap::value_parser!(u16).range(400..=599))]
    status: u16,
}

#[crate::console::command]
impl Down {
    async fn handle(self, app: &Application, console: &mut Console) -> crate::Result<()> {
        let secret = if self.with_secret {
            Some(crate::str::random(32))
        } else {
            self.secret.map(|secret| secret.trim_matches('/').to_owned())
        };
        let down = Maintenance {
            secret,
            redirect: self.redirect,
            retry: self.retry,
            refresh: self.refresh,
            status: self.status,
        };

        let config = app.config();
        let path = Maintenance::path(&config.app);
        down.write(&path)
            .with_context(|| format!("failed to write `{}`", path.display()))?;

        console.success("Application is now in maintenance mode.");
        if let Some(secret) = down.secret.as_deref().filter(|secret| !secret.is_empty()) {
            let url = config.app.url.trim_end_matches('/');
            console.info(format!("You can bypass maintenance mode at {url}/{secret}"));
        }
        Ok(())
    }
}

/// Bring the application out of maintenance mode.
#[derive(clap::Parser)]
#[command(name = "up")]
pub(super) struct Up;

#[crate::console::command]
impl Up {
    async fn handle(self, app: &Application, console: &mut Console) -> crate::Result<()> {
        let path = Maintenance::path(&app.config().app);
        if Maintenance::remove(&path).with_context(|| format!("failed to remove `{}`", path.display()))? {
            console.success("Application is now live.");
        } else {
            console.info("Application is already up.");
        }
        Ok(())
    }
}
