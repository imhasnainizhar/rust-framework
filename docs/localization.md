# Localization

- [Introduction](#introduction)
    - [Configuring the locale](#configuring-the-locale)
- [Defining translation strings](#defining-translation-strings)
    - [Using translation strings as keys](#using-translation-strings-as-keys)
    - [Using short keys](#using-short-keys)
- [Retrieving translation strings](#retrieving-translation-strings)
    - [Replacing parameters](#replacing-parameters)
    - [Pluralization](#pluralization)
- [Translations in views](#translations-in-views)
- [Changing the locale per request](#changing-the-locale-per-request)
    - [Detecting the browser's language](#detecting-the-browsers-language)
- [Translating validation messages](#translating-validation-messages)
- [Testing](#testing)

<a name="introduction"></a>
## Introduction

Localization lets your application show its text in your users' languages. Instead of writing English into your handlers and views, you ask for each string by its key, and Laravel picks the translation for the current locale from your application's `lang` directory:

```text
lang/
    en.json
    es.json
    es/
        messages.json
        validation.json
```

Laravel reads every file in `lang` when your application starts. If a file isn't valid, your application refuses to start and names the file, so a broken translation never surfaces halfway through a request.

In [debug mode](configuration.md#debug-mode), Laravel also checks the files at the start of each request and reads them again when they've changed, so your edits appear when you refresh the page. If an edit leaves a file invalid, Laravel logs the error and keeps showing the last valid translations until you fix it. Outside debug mode, Laravel never reads the files again, so restart your application when you deploy new translations.

<a name="configuring-the-locale"></a>
### Configuring the locale

`APP_LOCALE` sets your application's default locale, and `APP_FALLBACK_LOCALE` sets the locale Laravel tries when the current locale has no translation for a key. Both default to `en`:

```ini
APP_LOCALE=es
APP_FALLBACK_LOCALE=en
```

A locale may only contain letters, numbers, dashes, and underscores, such as `en`, `es`, or `pt_BR`. Name your files with the same spelling you use for the locale, so `pt_BR` reads `lang/pt_BR.json`.

You may read the current locale anywhere in your application:

```rust
use laravel::lang;

let locale = lang::locale();

if locale == "es" {
    // ...
}
```

<a name="defining-translation-strings"></a>
## Defining translation strings

<a name="using-translation-strings-as-keys"></a>
### Using translation strings as keys

Most applications have many strings, and inventing a short key for each one gets confusing. Instead, you may use each string's default text as its key. Store these translations in a JSON file named for the locale, directly inside `lang`:

```json
{
    "I love programming.": "Me encanta programar."
}
```

When a locale has no translation for a key, Laravel returns the key itself, so `lang::get("I love programming.")` shows the English text until you add a translation for it.

<a name="using-short-keys"></a>
### Using short keys

You may also group translations into files of their own, such as the strings for your navigation or your emails. A group's file lives in the locale's directory, and its values may be nested:

```json
{
    "welcome": "Welcome to our application!",
    "nav": {
        "home": "Home",
        "settings": "Settings"
    }
}
```

Read a grouped string with the file's name, followed by its path inside the file in "dot" notation. If this file is `lang/en/messages.json`, its keys are `messages.welcome`, `messages.nav.home`, and `messages.nav.settings`.

Every value in a translation file must be a string, or an object of strings in a group file.

<a name="retrieving-translation-strings"></a>
## Retrieving translation strings

`lang::get` returns the translation of a key for the current locale. The translation is a `Translation`, which you may format, convert into a `String`, or return in a page's props:

```rust
use laravel::lang;

let welcome = lang::get("messages.welcome").to_string();

let message = format!("{}!", lang::get("I love programming."));
```

Laravel looks for the key in the current locale first, then in the fallback locale. To translate into a specific locale instead, such as the language a user chose for their emails, pass it to `locale`:

```rust
use laravel::lang::{self, Locale};

let subject = lang::get("emails.welcome.subject")
    .locale(user.locale.clone())
    .to_string();
```

To check whether the current locale or the fallback locale has a translation for a key, call `lang::has("messages.welcome")`.

<a name="replacing-parameters"></a>
### Replacing parameters

A translation may contain placeholders, each a name with a leading colon:

```json
{
    "welcome": "Welcome, :name"
}
```

Add a value for each placeholder with `with`:

```rust
let welcome = lang::get("messages.welcome").with("name", "Dayle");
```

A placeholder written in capital letters, or with its first letter capitalized, gets the value in the same case:

```json
{
    "welcome": "Welcome, :NAME",
    "goodbye": "Goodbye, :Name"
}
```

Laravel fills in placeholders even when it returns the key itself, so `lang::get("Hello, :name").with("name", "Dayle")` reads "Hello, Dayle" before you've translated it.

<a name="pluralization"></a>
### Pluralization

Languages have different rules for plurals, so a translation may list several forms, separated by a pipe:

```json
{
    "apples": "There is one apple|There are many apples"
}
```

`lang::choice` chooses the form for a count, by the plural rules of the locale's language. English has two forms, one for exactly one and one for everything else, while languages such as Russian or Arabic have more:

```rust
let message = lang::choice("messages.apples", 10);
```

You may also give each form the counts it applies to. A count in braces matches exactly, and two counts in brackets match every count between them, including both ends. `*` leaves one end open:

```json
{
    "apples": "{0} There are none|[1,19] There are some|[20,*] There are many"
}
```

`choice` replaces `:count` with the count, and you may add other placeholders with `with`:

```json
{
    "minutes_ago": "{1} :value minute ago|[2,*] :value minutes ago"
}
```

```rust
let message = lang::choice("time.minutes_ago", 5).with("value", 5);
```

<a name="translations-in-views"></a>
## Translations in views

[Views](views.md) translate strings with the `trans` function. Pass each placeholder's value as a keyword argument:

```html
<h1>{{ trans("messages.welcome", name=user.name) }}</h1>
```

`trans_choice` chooses a form for a count, and `locale()` returns the current locale, such as for your document's `lang` attribute:

```html
<html lang="{{ locale() | replace('_', '-') }}">
    <p>{{ trans_choice("messages.apples", apples | length) }}</p>
</html>
```

Like any other value, translations are HTML-escaped when a view renders them.

<a name="changing-the-locale-per-request"></a>
## Changing the locale per request

Each request starts in your application's default locale. To change the locale for one request, call `lang::set_locale`. A [middleware](middleware.md) is a good place to do it, such as from a locale the user chose earlier and you kept in their [session](session.md):

```rust
use laravel::http::{Next, middleware};
use laravel::lang::{self, Locale};
use laravel::prelude::*;

const LOCALES: [&str; 2] = ["en", "es"];

#[middleware]
pub async fn set_locale(session: Session, request: Request, next: Next) -> Response {
    let chosen = session
        .get::<Locale>("locale")
        .filter(|locale| LOCALES.contains(&locale.as_str()));

    if let Some(locale) = chosen {
        lang::set_locale(locale);
    }

    next.run(request).await
}
```

The new locale applies to the rest of the request only, including its views and validation messages, so other users' requests keep their own locale.

<a name="detecting-the-browsers-language"></a>
### Detecting the browser's language

Browsers list the languages their user reads in the `Accept-Language` header, such as `es-MX,es;q=0.9,en;q=0.8`. To start a visitor who hasn't chosen a locale in the language their browser prefers, pass the locales you translate to `request.preferred_locale`. It returns the one the browser prefers most, or `None` when the browser accepts none of them:

```rust
#[middleware]
pub async fn set_locale(session: Session, request: Request, next: Next) -> Response {
    let chosen = session
        .get::<Locale>("locale")
        .filter(|locale| LOCALES.contains(&locale.as_str()))
        .or_else(|| request.preferred_locale(&LOCALES));

    if let Some(locale) = chosen {
        lang::set_locale(locale);
    }

    next.run(request).await
}
```

`preferred_locale` compares each language the browser lists with your locales, from the most preferred down. It ignores letter case and treats `-` and `_` alike, so `pt-br` matches `pt_BR`. When no locale has the same spelling, the language alone matches, so `es-MX` matches `es`, and then a locale of the same language, so `pt` matches `pt_BR`.

A `Locale` can only hold a valid locale, so reading one from user input checks it for you. `session.get::<Locale>` returns `None` for a value that isn't a valid locale, and so does `"../../etc".parse::<Locale>().ok()`. Write a locale you know is valid with `Locale::from_static("es")`. Checking the locale against the ones you translate, as the `LOCALES` list does, keeps a user from choosing a locale you can't show them.

<a name="translating-validation-messages"></a>
## Translating validation messages

Every built-in [validation rule](validation.md#custom-messages-and-labels) has an English message. To translate them, add a `validation` group for your locale. Most keys are the rule's name, as you write it in `#[validate(...)]`, and each value uses the same placeholders as the English message. A few messages have keys of their own, such as `password_letters` and `password_symbols` for the `password` rule's checks, and `invalid` for a value its field's type can't hold, so start from the full list that [`lang:publish`](#publishing-the-messages) writes:

```json
{
    "required": "El campo :attribute es obligatorio.",
    "email": "El campo :attribute debe ser una dirección de correo válida.",
    "max_length": "El campo :attribute no debe tener más de :max caracteres.",
    "attributes": {
        "email": "correo electrónico"
    }
}
```

<a name="publishing-the-messages"></a>
To start from every rule's English message, run `lang:publish`. It writes them to `lang/en/validation.json`, which you may copy into your locale's directory and translate. If the file already exists, `lang:publish` leaves it as it is, unless you pass `--force`:

```shell
laravel lang:publish
```

The `attributes` object names your fields in messages, so with this `lang/es/validation.json`, a missing `email` reads "El campo correo electrónico es obligatorio." To name a field inside a list, write `*` for its index, as in `{"members": {"*": {"name": "nombre"}}}` for `members.0.name`.

A message or label you set on the field itself with `.message(...)` or `label` takes precedence over your translations, and a rule your `validation` group leaves out keeps its English message.

When a JSON response has more than one error, its `message` adds a count of the rest, which you may translate with the keys `(and :count more error)` and `(and :count more errors)` in your locale's JSON file. The message for a response without field errors, `The given data was invalid.`, is a key too.

<a name="testing"></a>
## Testing

Your tests start in your application's default locale. To test code that translates, such as a function that builds an email's subject, set the locale at the start of the test:

```rust
use laravel::lang::{self, Locale};
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_subject_is_translated(app: Application) {
    lang::set_locale(Locale::from_static("es"));

    assert_eq!(welcome_subject(), "Bienvenido");
}
```

Each request in a test starts in the default locale too, as it does in production, so the locale you set in the test doesn't carry into `app.get(...)`. To test a page in another locale, send the request the way a user would choose the locale, such as with the session value your middleware reads:

```rust
app.get("/")
    .with_session(json!({ "locale": "es" }))
    .await
    .assert_see("Bienvenido");
```

To run every request of some tests in another locale, give those tests an application with [its own `APP_LOCALE`](testing.md#configuring-your-tests).
