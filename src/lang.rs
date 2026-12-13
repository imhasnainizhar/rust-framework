//! Translations of your application's text into your users' languages, read from the JSON files
//! in your application's `lang` directory.
//!
//! ```no_run
//! use laravel::lang::{self, Locale};
//!
//! # fn example() {
//! // `lang/es/messages.json` holds `{"welcome": "Bienvenido, :name"}`...
//! lang::set_locale(Locale::from_static("es"));
//!
//! let welcome = lang::get("messages.welcome").with("name", "Taylor").to_string();
//! let apples = lang::choice("messages.apples", 3).to_string();
//! # }
//! ```
//!
//! See [Localization](https://github.com/laravel/rust-framework/blob/0.x/docs/localization.md).

pub(crate) use laravel_core::lang::Translator;
#[doc(inline)]
pub use laravel_core::lang::{InvalidLocale, Locale, Translation, choice, get, has, locale, set_locale};
