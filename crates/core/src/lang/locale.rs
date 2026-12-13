use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A locale, such as `en`, `es`, or `pt_BR`, which names the translation files Laravel reads for
/// it.
///
/// A locale only holds letters, numbers, dashes, and underscores, so a locale from user input can't
/// name a path outside the `lang` directory. Parse one from text with [`str::parse`], or write a
/// known locale with [`Locale::from_static`]:
///
/// ```
/// use laravel::lang::Locale;
///
/// let spanish = Locale::from_static("es");
/// let chosen: Locale = "pt_BR".parse().unwrap();
///
/// assert!("../etc".parse::<Locale>().is_err());
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Locale(Cow<'static, str>);

impl Locale {
    /// A locale written in your code, such as `Locale::from_static("es")`.
    ///
    /// # Panics
    ///
    /// Panics when `locale` isn't a valid locale.
    #[must_use]
    #[track_caller]
    pub fn from_static(locale: &'static str) -> Self {
        match check(locale) {
            Ok(()) => Self(Cow::Borrowed(locale)),
            Err(error) => panic!("{error}"),
        }
    }

    /// Returns the locale as written, such as `pt_BR`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the locale's language, the part before any region, so `pt_BR` and `pt-BR` return
    /// `pt`.
    #[must_use]
    pub fn language(&self) -> &str {
        self.0.split(['_', '-']).next().unwrap_or_default()
    }
}

/// The error for text that isn't a valid [`Locale`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a valid locale: a locale may only contain letters, numbers, dashes, and underscores")]
pub struct InvalidLocale(String);

fn check(locale: &str) -> Result<(), InvalidLocale> {
    let valid = !locale.is_empty()
        && locale
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-'));

    if valid {
        Ok(())
    } else {
        Err(InvalidLocale(locale.to_owned()))
    }
}

impl FromStr for Locale {
    type Err = InvalidLocale;

    fn from_str(locale: &str) -> Result<Self, Self::Err> {
        check(locale)?;
        Ok(Self(Cow::Owned(locale.to_owned())))
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl PartialEq<str> for Locale {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Locale {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl Serialize for Locale {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Locale {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let locale = String::deserialize(deserializer)?;
        check(&locale).map_err(serde::de::Error::custom)?;
        Ok(Self(Cow::Owned(locale)))
    }
}
