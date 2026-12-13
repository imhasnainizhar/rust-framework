//! The middleware that answers every request with an error while the application is down for maintenance.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::config::app::App as AppConfig;
use crate::error::Result;
use crate::http::{Middleware, Next, Redirect, Request, Response};
use laravel_core::cookie::{Cookie, SameSite};

const COOKIE: &str = "laravel_maintenance";
const COOKIE_LIFETIME: Duration = Duration::from_secs(12 * 60 * 60);

/// Answers every request with a `503 Service Unavailable` while the application is down for
/// maintenance, so you can deploy or migrate without serving half-updated pages.
///
/// Turn maintenance mode on with `down` and off with `up`:
///
/// ```text
/// laravel down --secret my-secret --retry 60
/// laravel up
/// ```
///
/// `down` writes `storage/framework/down`, and every process that serves the same storage
/// directory sees it at once. Without the file, the middleware costs one file-system check per
/// request. If the file is unreadable or invalid, the application stays down.
///
/// While the application is down, a request to `/{secret}` sets a cookie that lets that browser
/// through for 12 hours, then redirects it to `/`. Changing the secret ends every earlier bypass.
/// Customize the error page in `resources/views/errors/503.html`.
///
/// `PreventRequestsDuringMaintenance` is global middleware. To keep some paths available, such as
/// a health check, replace it with one that excepts them:
///
/// ```
/// use laravel::http::MiddlewareConfig;
/// use laravel::http::middleware::PreventRequestsDuringMaintenance;
///
/// fn configure(middleware: &mut MiddlewareConfig) {
///     middleware.replace(PreventRequestsDuringMaintenance::new().except(["health", "webhooks/*"]));
/// }
/// ```
#[derive(Debug, Clone, Default)]
pub struct PreventRequestsDuringMaintenance {
    except: Vec<String>,
}

impl PreventRequestsDuringMaintenance {
    /// Block every path while the application is down. This is the default.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keep these paths available while the application is down. A `*` is a wildcard, as in
    /// `webhooks/*`. Leading and trailing slashes don't matter.
    #[must_use]
    pub fn except<I, S>(mut self, paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.except.extend(paths.into_iter().map(Into::into));
        self
    }

    /// Whether the application is down, with one file-system check.
    pub(crate) fn is_down(parts: &http::request::Parts) -> bool {
        use crate::context::Internals as _;

        let path = crate::context::Context::with_current(|context| Maintenance::path(&context.config().app))
            .unwrap_or_else(|| Maintenance::path(&crate::config::config_of(&parts.extensions).app));
        path.exists()
    }

    fn bypass_cookie(request: &Request, secret: &str) -> Cookie {
        let expires = unix_seconds(crate::clock::system_now() + COOKIE_LIFETIME);
        let value = format!("{expires}.{}", sign(secret, expires));

        Cookie::new(COOKIE, value)
            .max_age(COOKIE_LIFETIME)
            .http_only(true)
            .same_site(SameSite::Lax)
            .path("/")
            .secure(request.is_secure())
    }

    fn has_bypass_cookie(request: &Request, secret: &str) -> bool {
        let Some(value) = request.cookie(COOKIE) else {
            return false;
        };
        let Some((expires, signature)) = value.split_once('.') else {
            return false;
        };
        let Ok(expires) = expires.parse::<u64>() else {
            return false;
        };

        let valid = sign(secret, expires).as_bytes().ct_eq(signature.as_bytes()).unwrap_u8() == 1;
        valid && expires > unix_seconds(crate::clock::system_now())
    }
}

impl Middleware for PreventRequestsDuringMaintenance {
    async fn handle(&self, request: Request, next: Next) -> Result<Response> {
        let path = Maintenance::path(&request.shared_config().app);
        let Some(down) = Maintenance::read(&path) else {
            return Ok(next.run(request).await);
        };

        if self.except.iter().any(|pattern| request.resembles(pattern)) {
            return Ok(next.run(request).await);
        }

        if let Some(secret) = down.secret.as_deref().filter(|secret| !secret.is_empty()) {
            if request.path().trim_matches('/') == secret {
                let cookie = Self::bypass_cookie(&request, secret);
                return Ok(Response::new(Redirect::to("/").with_cookie(cookie)));
            }
            if Self::has_bypass_cookie(&request, secret) {
                return Ok(next.run(request).await);
            }
        }

        if let Some(redirect) = down.redirect.as_deref()
            && request.path().trim_matches('/') != path_of(redirect).trim_matches('/')
        {
            return Ok(Response::new(Redirect::to(redirect)));
        }

        // A hand-edited file may hold any number, and `abort` panics on one that isn't an error status...
        let status = http::StatusCode::from_u16(down.status)
            .ok()
            .filter(|status| status.is_client_error() || status.is_server_error())
            .unwrap_or(http::StatusCode::SERVICE_UNAVAILABLE);
        let mut error = crate::abort(status);
        if let Some(seconds) = down.retry {
            error = error.with_header("retry-after", seconds.to_string());
        }
        if let Some(seconds) = down.refresh {
            error = error.with_header("refresh", seconds.to_string());
        }
        Err(error)
    }
}

/// The path of a redirect target, without its scheme, host, query, or fragment, so that a target
/// such as `https://example.com/status?from=down` isn't redirected to itself.
fn path_of(target: &str) -> &str {
    let target = target.split(['?', '#']).next().unwrap_or_default();
    match target.split_once("://") {
        Some((_, rest)) => rest.find('/').map_or("", |slash| &rest[slash..]),
        None => target,
    }
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn sign(secret: &str, expires: u64) -> String {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any size");
    mac.update(expires.to_string().as_bytes());

    hex::encode(mac.finalize().into_bytes())
}

/// The contents of `storage/framework/down`.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Maintenance {
    /// The path that sets the bypass cookie, and the key that signs the cookie.
    pub secret: Option<String>,
    /// The path to redirect to while down.
    pub redirect: Option<String>,
    /// The seconds for the `Retry-After` header.
    pub retry: Option<u64>,
    /// The seconds for the `Refresh` header.
    pub refresh: Option<u64>,
    /// The status of the error response.
    #[serde(default = "default_status")]
    pub status: u16,
}

const fn default_status() -> u16 {
    503
}

impl Default for Maintenance {
    fn default() -> Self {
        Self {
            secret: None,
            redirect: None,
            retry: None,
            refresh: None,
            status: default_status(),
        }
    }
}

impl Maintenance {
    /// Where the file lives.
    #[must_use]
    pub fn path(app: &AppConfig) -> PathBuf {
        app.storage_path("framework/down")
    }

    /// Read the file, or `None` when the application is up. A file that can't be read or parsed
    /// still means the application is down, so it reads as the defaults.
    #[must_use]
    pub fn read(path: &Path) -> Option<Self> {
        match std::fs::read(path) {
            Ok(contents) => Some(serde_json::from_slice(&contents).unwrap_or_default()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(_) => Some(Self::default()),
        }
    }

    /// Write the file atomically, so a request never reads half of it.
    ///
    /// # Errors
    ///
    /// Fails when the directory or file can't be written.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }
        let temporary = path.with_extension("tmp");
        std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&temporary, path)
    }

    /// Remove the file. Returns `false` when the application was already up.
    ///
    /// # Errors
    ///
    /// Fails when the file exists but can't be removed.
    pub fn remove(path: &Path) -> io::Result<bool> {
        match std::fs::remove_file(path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}
