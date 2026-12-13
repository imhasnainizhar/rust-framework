//! `laravel::lang`, which the `laravel-rust` package documents.

mod catalog;
mod locale;
mod negotiate;
mod plural;

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use serde::{Serialize, Serializer};

use self::catalog::{Catalog, Fingerprint};
pub use self::locale::{InvalidLocale, Locale};
pub use self::negotiate::preferred;
use crate::config::Config;
use crate::context::{Context, Internals as _};

/// The application's translations, read from its `lang` directory when it starts, and again when
/// the files change in debug mode.
#[derive(Debug)]
pub struct Translator(Source);

#[derive(Debug)]
enum Source {
    /// The translations read at startup, outside debug mode.
    Fixed(Arc<Catalog>),
    /// In debug mode, the translations as the files were when a request last checked them.
    Reloading {
        directory: PathBuf,
        loaded: Mutex<(Fingerprint, Arc<Catalog>)>,
    },
}

/// The translations a request in debug mode reads, checked against the files on its first lookup.
#[derive(Default)]
struct Snapshot(OnceLock<Arc<Catalog>>);

impl Translator {
    /// Reads every translation file in the application's `lang` directory.
    ///
    /// # Errors
    ///
    /// Returns a description of the first file that can't be read, isn't valid JSON, holds a value
    /// that isn't a string, or isn't named for a locale.
    pub fn load(config: &Config) -> Result<Self, String> {
        let directory = config.app.base_path.join("lang");
        let fingerprint = catalog::fingerprint(&directory);
        let catalog = Arc::new(Catalog::load(&directory)?);
        if !config.app.debug {
            return Ok(Self(Source::Fixed(catalog)));
        }

        Ok(Self(Source::Reloading {
            directory,
            loaded: Mutex::new((fingerprint, catalog)),
        }))
    }

    /// The translations for `context`. In debug mode, a request's first lookup reads the files
    /// again when they changed, and the rest of the request reads the same translations.
    fn catalog(&self, context: &Context) -> Arc<Catalog> {
        match &self.0 {
            Source::Fixed(catalog) => Arc::clone(catalog),
            Source::Reloading { directory, loaded } => {
                let snapshot = context.local::<Snapshot>();
                Arc::clone(snapshot.0.get_or_init(|| reload(directory, loaded)))
            }
        }
    }
}

/// The current translations, read again when the files changed since the last check. When the new
/// files are invalid, the last valid translations stay in use and the error is reported once.
fn reload(directory: &Path, loaded: &Mutex<(Fingerprint, Arc<Catalog>)>) -> Arc<Catalog> {
    let fingerprint = catalog::fingerprint(directory);
    let mut loaded = loaded.lock().unwrap_or_else(PoisonError::into_inner);
    if loaded.0 != fingerprint {
        loaded.0 = fingerprint;
        match Catalog::load(directory) {
            Ok(catalog) => loaded.1 = Arc::new(catalog),
            Err(error) => crate::report(crate::Error::msg(format!(
                "the application's translations are invalid, so the last valid translations stay in use: {error}"
            ))),
        }
    }

    Arc::clone(&loaded.1)
}

/// The locale a context switched to with [`set_locale`]. `None` keeps the configured locale.
#[derive(Default)]
struct Current(Mutex<Option<Locale>>);

fn current(context: &Context) -> Locale {
    let chosen = context.local::<Current>();
    let chosen = chosen.0.lock().unwrap_or_else(PoisonError::into_inner);

    chosen.clone().unwrap_or_else(|| context.config().app.locale.clone())
}

/// Returns the current locale: the one [`set_locale`] chose for this request or command, or else
/// `APP_LOCALE`.
///
/// # Panics
///
/// Panics outside the application.
#[must_use]
pub fn locale() -> Locale {
    current(&Context::expect("laravel::lang::locale()"))
}

/// Changes the locale for the rest of the current request or command. Other requests keep their
/// own locale.
///
/// # Panics
///
/// Panics outside the application.
pub fn set_locale(locale: Locale) {
    let chosen = Context::expect("laravel::lang::set_locale()").local::<Current>();
    *chosen.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(locale);
}

/// Returns whether the current locale or the fallback locale translates `key`.
///
/// # Panics
///
/// Panics outside the application.
#[must_use]
pub fn has(key: &str) -> bool {
    let context = Context::expect("laravel::lang::has()");
    let locale = current(&context);

    context
        .part::<Translator>()
        .catalog(&context)
        .find(key, &locale, &context.config().app.fallback_locale)
        .is_some()
}

/// Returns the translation of `key` into the current locale. The translation is the key itself
/// when neither the current locale nor the fallback locale translates it.
pub fn get(key: impl Into<String>) -> Translation {
    Translation {
        key: key.into(),
        count: None,
        locale: None,
        replacements: Vec::new(),
        context: Context::current(),
    }
}

/// Returns the plural form of `key` for `count`, with `:count` replaced by the count.
pub fn choice(key: impl Into<String>, count: impl TryInto<i64>) -> Translation {
    Translation {
        count: Some(count.try_into().unwrap_or(i64::MAX)),
        ..get(key)
    }
}

/// The current locale's line for `key`, or the fallback locale's, without its placeholders
/// filled in. `None` outside the application or when neither locale translates the key.
#[doc(hidden)]
#[must_use]
pub fn line(key: &str) -> Option<String> {
    Context::with_current(|context| {
        let locale = current(context);
        context
            .part::<Translator>()
            .catalog(context)
            .find(key, &locale, &context.config().app.fallback_locale)
            .map(|(line, _)| line.to_owned())
    })
    .flatten()
}

/// A translation from [`get`] or [`choice`], which reads its line when it's formatted.
///
/// Format it, convert it into a `String`, or serialize it, such as in a page's props, and it reads
/// as its text. It reads the translations of the request or command that created it, even when
/// it's formatted on another thread. Created outside the application, it reads as its key with
/// its placeholders filled.
#[derive(Clone, Debug)]
#[must_use]
pub struct Translation {
    key: String,
    count: Option<i64>,
    locale: Option<Locale>,
    replacements: Vec<(String, String)>,
    /// The request or command the translation was created in.
    context: Option<Context>,
}

impl Translation {
    /// Adds a value for a placeholder. Name the placeholder without its leading colon, such as
    /// `name` for `:name`. The value also fills `:Name`, with its first letter capitalized, and
    /// `:NAME`, in capital letters.
    pub fn with(mut self, name: impl Into<String>, value: impl fmt::Display) -> Self {
        self.replacements.push((name.into(), value.to_string()));
        self
    }

    /// Translates into `locale` instead of the current locale.
    pub fn locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    fn render(&self) -> String {
        let context = self.context.clone().or_else(Context::current);
        let locale = self
            .locale
            .clone()
            .or_else(|| context.as_ref().map(current))
            .unwrap_or_else(|| Locale::from_static("en"));
        let catalog = context
            .as_ref()
            .map(|context| (context.part::<Translator>().catalog(context), context.config()));
        let (line, found_in) = catalog
            .as_ref()
            .and_then(|(catalog, config)| catalog.find(&self.key, &locale, &config.app.fallback_locale))
            .unwrap_or((&self.key, &locale));

        let Some(count) = self.count else {
            return replace(line, &self.replacements);
        };
        let mut replacements = vec![("count".to_owned(), count.to_string())];
        replacements.extend(self.replacements.iter().cloned());

        replace(plural::choose(line, count, found_in), &replacements)
    }
}

impl fmt::Display for Translation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.render())
    }
}

impl From<Translation> for String {
    fn from(translation: Translation) -> Self {
        translation.render()
    }
}

impl Serialize for Translation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.render())
    }
}

/// Fills each `:name` placeholder in `line`. A placeholder whose name matches no replacement
/// exactly takes a replacement's value capitalized for `:Name` or in capitals for `:NAME`.
fn replace(line: &str, replacements: &[(String, String)]) -> String {
    let mut output = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find(':') {
        output.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        match value(name, replacements) {
            Some(value) => output.push_str(&value),
            None => {
                output.push(':');
                output.push_str(name);
            }
        }
        rest = after;
    }
    output.push_str(rest);

    output
}

fn value(placeholder: &str, replacements: &[(String, String)]) -> Option<String> {
    if placeholder.is_empty() {
        return None;
    }
    if let Some((_, value)) = replacements.iter().find(|(name, _)| name == placeholder) {
        return Some(value.clone());
    }
    replacements.iter().find_map(|(name, value)| {
        if capitalize(name) == placeholder {
            Some(capitalize(value))
        } else if name.to_uppercase() == placeholder {
            Some(value.to_uppercase())
        } else {
            None
        }
    })
}

fn capitalize(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + characters.as_str()
    })
}
