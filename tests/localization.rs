use std::path::Path;

use laravel::Application;
use laravel::config::Env;
use laravel::foundation::StartupError;
use laravel::http::Json;
use laravel::lang::{self, Locale};
use laravel::routing::Router;
use laravel::testing::{MakesConsoleRequests, MakesHttpRequests};
use laravel::validation::{Valid, Validate};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::support::TempDir;

const EN_MESSAGES: (&str, &str) = (
    "lang/en/messages.json",
    r#"{"welcome": "Welcome, :name", "only_english": "Only in English", "nav": {"home": "Home"}}"#,
);

const ES_MESSAGES: (&str, &str) = (
    "lang/es/messages.json",
    r#"{"welcome": "Bienvenido, :name", "nav": {"home": "Inicio", "settings": "Ajustes"}}"#,
);

const ES_JSON: (&str, &str) = (
    "lang/es.json",
    r#"{"I love programming.": "Me encanta programar.", "Hello, :name": "Hola, :name"}"#,
);

fn root(name: &str, files: &[(&str, &str)]) -> TempDir {
    TempDir::with_files(&format!("lang-{name}"), files)
}

fn configure(root: &Path, locale: &str) -> laravel::foundation::ApplicationBuilder {
    Application::configure().replace_env(Env::from_iter([
        ("APP_BASE_PATH", root.to_str().unwrap()),
        ("APP_LOCALE", locale),
        ("APP_FALLBACK_LOCALE", "en"),
    ]))
}

fn app(root: &Path, locale: &str) -> Application {
    configure(root, locale).create()
}

fn startup_error(files: &[(&str, &str)]) -> StartupError {
    let root = root("invalid", files);
    match configure(&root, "en").try_create() {
        Ok(_) => panic!("the application should refuse to start"),
        Err(error) => error,
    }
}

#[tokio::test]
async fn the_locale_defaults_to_english() {
    let app = Application::configure().replace_env(Env::default()).create();

    app.scope(async || {
        assert_eq!(laravel::config().app.locale, "en");
        assert_eq!(laravel::config().app.fallback_locale, "en");
        assert_eq!(lang::locale(), "en");
    })
    .await;
}

#[tokio::test]
async fn sentence_keys_translate_into_the_current_locale() {
    let root = root("sentences", &[ES_JSON]);

    app(&root, "es")
        .scope(async || {
            assert_eq!(lang::get("I love programming.").to_string(), "Me encanta programar.");
            assert_eq!(
                lang::get("Hello, :name").with("name", "Dayle").to_string(),
                "Hola, Dayle"
            );
        })
        .await;
}

#[tokio::test]
async fn group_keys_read_nested_values_by_their_path() {
    let root = root("groups", &[ES_MESSAGES]);

    app(&root, "es")
        .scope(async || {
            assert_eq!(lang::get("messages.nav.home").to_string(), "Inicio");
            assert_eq!(lang::get("messages.nav.settings").to_string(), "Ajustes");
            assert_eq!(
                lang::get("messages.welcome").with("name", "Taylor").to_string(),
                "Bienvenido, Taylor"
            );
        })
        .await;
}

#[tokio::test]
async fn a_missing_key_returns_the_key_with_its_placeholders_filled() {
    let root = root("missing", &[]);

    app(&root, "es")
        .scope(async || {
            assert_eq!(lang::get("messages.unknown").to_string(), "messages.unknown");
            assert_eq!(
                lang::get("Hello, :name").with("name", "Dayle").to_string(),
                "Hello, Dayle"
            );
            assert!(!lang::has("messages.unknown"));
        })
        .await;
}

#[tokio::test]
async fn the_fallback_locale_fills_in_missing_translations() {
    let root = root("fallback", &[EN_MESSAGES, ES_MESSAGES]);

    app(&root, "es")
        .scope(async || {
            assert_eq!(lang::get("messages.nav.home").to_string(), "Inicio");
            assert_eq!(lang::get("messages.only_english").to_string(), "Only in English");
            assert!(lang::has("messages.only_english"));
        })
        .await;
}

#[tokio::test]
async fn placeholders_match_the_case_they_are_written_in() {
    let root = root(
        "cases",
        &[(
            "lang/en.json",
            r#"{"greeting": ":name, :Name, :NAME, :names", "exact": ":Name"}"#,
        )],
    );

    app(&root, "en")
        .scope(async || {
            assert_eq!(
                lang::get("greeting")
                    .with("name", "dayle")
                    .with("names", "everyone")
                    .to_string(),
                "dayle, Dayle, DAYLE, everyone"
            );
            assert_eq!(
                lang::get("exact")
                    .with("name", "dayle")
                    .with("Name", "Taylor")
                    .to_string(),
                "Taylor",
                "a replacement named exactly like the placeholder wins"
            );
            assert_eq!(lang::get("Total: :amount").with("amount", 42).to_string(), "Total: 42");
            assert_eq!(lang::get(":missing stays").to_string(), ":missing stays");
        })
        .await;
}

#[tokio::test]
async fn a_translation_can_be_read_in_another_locale() {
    let root = root("explicit", &[EN_MESSAGES, ES_MESSAGES]);

    app(&root, "en")
        .scope(async || {
            let home = lang::get("messages.nav.home").locale(Locale::from_static("es"));

            assert_eq!(home.to_string(), "Inicio");
            assert_eq!(lang::get("messages.nav.home").to_string(), "Home");
            assert_eq!(
                lang::get("messages.only_english")
                    .locale(Locale::from_static("es"))
                    .to_string(),
                "Only in English"
            );
        })
        .await;
}

#[tokio::test]
async fn a_translation_serializes_as_its_text() {
    let root = root("serialize", &[ES_MESSAGES]);

    app(&root, "es")
        .scope(async || {
            let value = serde_json::to_value(lang::get("messages.welcome").with("name", "Taylor")).unwrap();
            let text: String = lang::get("messages.nav.home").into();

            assert_eq!(value, json!("Bienvenido, Taylor"));
            assert_eq!(text, "Inicio");
        })
        .await;
}

#[tokio::test]
async fn setting_the_locale_changes_only_the_current_request() {
    let root = root("requests", &[EN_MESSAGES, ES_MESSAGES]);
    let app = configure(&root, "en")
        .with_routing(|routing, _| {
            routing.api(|route: &mut Router| {
                route.get("/spanish", || async {
                    lang::set_locale(Locale::from_static("es"));
                    Json(json!({"locale": lang::locale(), "home": lang::get("messages.nav.home")}))
                });
                route.get("/default", || async {
                    Json(json!({"locale": lang::locale(), "home": lang::get("messages.nav.home")}))
                });
            });
        })
        .create();

    assert_eq!(
        app.get("/api/spanish").await.json(),
        json!({"locale": "es", "home": "Inicio"})
    );
    assert_eq!(
        app.get("/api/default").await.json(),
        json!({"locale": "en", "home": "Home"})
    );

    app.scope(async || {
        lang::set_locale(Locale::from_static("es"));
        assert_eq!(lang::get("messages.nav.home").to_string(), "Inicio");
    })
    .await;
    app.scope(async || assert_eq!(lang::locale(), "en")).await;
}

#[tokio::test]
async fn choice_picks_english_forms_by_count() {
    let root = root(
        "english-plurals",
        &[(
            "lang/en/messages.json",
            r#"{"apples": "There is one apple|There are :count apples", "single": "Only one form"}"#,
        )],
    );

    app(&root, "en")
        .scope(async || {
            assert_eq!(lang::choice("messages.apples", 1).to_string(), "There is one apple");
            assert_eq!(lang::choice("messages.apples", 0).to_string(), "There are 0 apples");
            assert_eq!(lang::choice("messages.apples", 2).to_string(), "There are 2 apples");
            assert_eq!(
                lang::choice("messages.apples", vec![1, 2, 3].len()).to_string(),
                "There are 3 apples"
            );
            assert_eq!(lang::choice("messages.single", 5).to_string(), "Only one form");
        })
        .await;
}

#[tokio::test]
async fn choice_matches_explicit_counts_and_ranges_first() {
    let root = root(
        "ranges",
        &[(
            "lang/en/messages.json",
            r#"{
                "apples": "{0} There are none|[1,19] There are some|[20,*] There are many",
                "below": "[*,0] Nothing or less|{1} :count item|[2,*] :count items",
                "minutes": "{1} :value minute ago|[2,*] :value minutes ago"
            }"#,
        )],
    );

    app(&root, "en")
        .scope(async || {
            assert_eq!(lang::choice("messages.apples", 0).to_string(), "There are none");
            assert_eq!(lang::choice("messages.apples", 1).to_string(), "There are some");
            assert_eq!(lang::choice("messages.apples", 19).to_string(), "There are some");
            assert_eq!(lang::choice("messages.apples", 20).to_string(), "There are many");
            assert_eq!(lang::choice("messages.apples", 1000).to_string(), "There are many");
            assert_eq!(lang::choice("messages.below", -3).to_string(), "Nothing or less");
            assert_eq!(lang::choice("messages.below", 1).to_string(), "1 item");
            assert_eq!(lang::choice("messages.below", 7).to_string(), "7 items");
            assert_eq!(
                lang::choice("messages.minutes", 5).with("value", 5).to_string(),
                "5 minutes ago"
            );
        })
        .await;
}

#[tokio::test]
async fn choice_follows_each_languages_plural_rules() {
    let root = root(
        "plural-rules",
        &[
            ("lang/ru.json", r#"{"files": ":count файл|:count файла|:count файлов"}"#),
            ("lang/fr.json", r#"{"files": ":count fichier|:count fichiers"}"#),
            ("lang/ja.json", r#"{"files": ":count ファイル|unused"}"#),
            (
                "lang/ru_RU.json",
                r#"{"files": ":count файл|:count файла|:count файлов"}"#,
            ),
        ],
    );

    app(&root, "en")
        .scope(async || {
            let files = |locale: &'static str, count: i64| {
                lang::choice("files", count)
                    .locale(Locale::from_static(locale))
                    .to_string()
            };

            assert_eq!(files("ru", 1), "1 файл");
            assert_eq!(files("ru", 3), "3 файла");
            assert_eq!(files("ru", 5), "5 файлов");
            assert_eq!(files("ru", 11), "11 файлов");
            assert_eq!(files("ru", 21), "21 файл");
            assert_eq!(files("ru", 22), "22 файла");
            assert_eq!(files("ru_RU", 22), "22 файла", "a region uses its language's rules");
            assert_eq!(files("fr", 0), "0 fichier");
            assert_eq!(files("fr", 1), "1 fichier");
            assert_eq!(files("fr", 2), "2 fichiers");
            assert_eq!(files("ja", 7), "7 ファイル");
        })
        .await;
}

#[test]
fn a_locale_only_holds_letters_numbers_dashes_and_underscores() {
    for valid in ["en", "pt_BR", "zh-Hant", "es419"] {
        let locale: Locale = valid.parse().unwrap();
        assert_eq!(locale.as_str(), valid);
        assert_eq!(locale.to_string(), valid);
    }

    for invalid in ["", "../etc", "en us", "en/US", "es.json", "é"] {
        assert!(invalid.parse::<Locale>().is_err(), "{invalid:?} should be rejected");
    }

    assert!(serde_json::from_value::<Locale>(json!("../../etc")).is_err());
    assert_eq!(serde_json::from_value::<Locale>(json!("es")).unwrap(), "es");
    assert_eq!(
        serde_json::to_value(Locale::from_static("pt_BR")).unwrap(),
        json!("pt_BR")
    );
}

#[test]
#[should_panic(expected = "not a valid locale")]
fn a_static_locale_must_be_valid() {
    let _ = Locale::from_static("../etc");
}

#[test]
fn an_invalid_app_locale_stops_the_application() {
    let Err(error) = Application::configure()
        .replace_env(Env::from_iter([("APP_LOCALE", "../etc")]))
        .try_create()
    else {
        panic!("the application should refuse to start");
    };

    assert!(matches!(error, StartupError::Env(_)), "{error:?}");
}

#[test]
fn malformed_translation_files_stop_the_application() {
    for files in [
        &[("lang/es.json", "{not json")][..],
        &[("lang/es.json", r#"{"nested": {"key": "value"}}"#)][..],
        &[("lang/es/messages.json", r#"{"count": 3}"#)][..],
        &[("lang/es/messages.json", r#"["a list"]"#)][..],
        &[("lang/bad locale.json", "{}")][..],
    ] {
        let error = startup_error(files);

        assert!(matches!(error, StartupError::Translations(_)), "{files:?}: {error:?}");
    }
}

#[test]
fn the_startup_error_names_the_broken_file() {
    let error = startup_error(&[("lang/es/messages.json", r#"{"count": 3}"#)]);

    let message = error.to_string();
    assert!(message.contains("messages.json"), "{message}");
    assert!(message.contains("count"), "{message}");
}

#[test]
fn files_other_than_json_are_ignored() {
    let root = root(
        "ignored",
        &[("lang/.gitkeep", ""), ("lang/es/README.md", "notes"), ES_JSON],
    );

    assert!(configure(&root, "es").try_create().is_ok());
}

#[derive(Debug, Deserialize, Serialize, Validate)]
#[validate(anyone)]
struct Signup {
    #[validate(required, email)]
    email: String,
    #[validate(required, max_length(3))]
    name: String,
    #[validate(required.message("Escribe tu :attribute."), label = "ciudad natal")]
    city: String,
}

fn validating_app(root: &Path, locale: &str) -> Application {
    configure(root, locale)
        .with_routing(|routing, _| {
            routing.api(|route: &mut Router| {
                route.post("/signup", |Valid(input): Valid<Signup>| async { Json(input) });
            });
        })
        .create()
}

const ES_VALIDATION: (&str, &str) = (
    "lang/es/validation.json",
    r#"{
        "required": "El campo :attribute es obligatorio.",
        "email": "El campo :attribute debe ser un correo válido.",
        "attributes": {"email": "correo electrónico", "city": "ciudad"}
    }"#,
);

#[tokio::test]
async fn validation_messages_use_the_locales_validation_group() {
    let root = root("validation", &[ES_VALIDATION]);

    let response = validating_app(&root, "es")
        .post("/api/signup")
        .json(json!({"email": "", "name": "Taylor", "city": ""}))
        .await;

    response.assert_status(422);
    assert_eq!(
        response.json()["errors"],
        json!({
            "email": ["El campo correo electrónico es obligatorio."],
            "name": ["The name field must not be greater than 3 characters."],
            "city": ["Escribe tu ciudad natal."],
        })
    );
}

#[tokio::test]
async fn validation_messages_stay_english_without_translations() {
    let root = root("validation-english", &[ES_VALIDATION]);

    let response = validating_app(&root, "en")
        .post("/api/signup")
        .json(json!({"email": "not-an-email", "name": "Al", "city": "Paris"}))
        .await;

    assert_eq!(
        response.json()["errors"],
        json!({"email": ["The email field must be a valid email address."]})
    );
}

#[tokio::test]
async fn the_error_count_in_a_json_message_is_translated() {
    let root = root(
        "validation-count",
        &[
            ES_VALIDATION,
            (
                "lang/es.json",
                r#"{"(and :count more error)": "(y :count error más)", "(and :count more errors)": "(y :count errores más)"}"#,
            ),
        ],
    );
    let app = validating_app(&root, "es");

    let two = app
        .post("/api/signup")
        .json(json!({"email": "", "name": "Al", "city": ""}))
        .await;
    let three = app
        .post("/api/signup")
        .json(json!({"email": "", "name": "", "city": ""}))
        .await;

    assert_eq!(
        two.json()["message"],
        "El campo correo electrónico es obligatorio. (y 1 error más)"
    );
    assert_eq!(
        three.json()["message"],
        "El campo correo electrónico es obligatorio. (y 2 errores más)"
    );
}

#[cfg(feature = "minijinja")]
#[tokio::test]
async fn views_translate_with_trans_trans_choice_and_locale() {
    use laravel::view::{Html, data, view};

    let root = root(
        "views",
        &[
            (
                "lang/es/messages.json",
                r#"{"welcome": "Bienvenido, :name", "apples": "una manzana|:count manzanas"}"#,
            ),
            (
                "resources/views/home.html",
                r#"<html lang="{{ locale() }}"><h1>{{ trans("messages.welcome", name=name) }}</h1><p>{{ trans_choice("messages.apples", apples | length) }}</p><p>{{ trans("Hello <b>:name</b>", name="x") }}</p></html>"#,
            ),
        ],
    );

    let html = app(&root, "es")
        .scope(async || {
            view("home", data! { name => "Taylor", apples => [1, 2, 3] })
                .render()
                .map(Html::into_string)
        })
        .await
        .unwrap();

    assert_eq!(
        html,
        r#"<html lang="es"><h1>Bienvenido, Taylor</h1><p>3 manzanas</p><p>Hello &lt;b&gt;x&lt;/b&gt;</p></html>"#
    );
}

#[tokio::test]
async fn lang_publish_writes_the_english_validation_messages_to_translate() {
    let root = root("publish", &[]);
    let app = app(&root, "en");

    app.command("lang:publish")
        .await
        .assert_successful()
        .assert_error_output_contains("lang/en/validation.json");

    let published: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("lang/en/validation.json")).unwrap()).unwrap();
    assert_eq!(published["required"], "The :attribute field is required.");
    assert_eq!(
        published["max_length"],
        "The :attribute field must not be greater than :max characters."
    );
    assert_eq!(published["invalid"], "The :attribute field is invalid.");
    assert_eq!(published["attributes"], json!({}));
    assert!(
        published
            .as_object()
            .unwrap()
            .values()
            .all(|value| value.is_string() || value == &json!({})),
        "every message is a string"
    );
    assert!(
        configure(&root, "en").try_create().is_ok(),
        "the published file is a valid translation file"
    );
}

#[tokio::test]
async fn lang_publish_keeps_an_existing_file_unless_forced() {
    let root = root(
        "publish-existing",
        &[("lang/en/validation.json", r#"{"required": "Mine"}"#)],
    );
    let app = app(&root, "en");
    let contents = || std::fs::read_to_string(root.join("lang/en/validation.json")).unwrap();

    app.command("lang:publish")
        .await
        .assert_successful()
        .assert_error_output_contains("already exists");
    assert_eq!(contents(), r#"{"required": "Mine"}"#);

    app.command("lang:publish --force").await.assert_successful();
    assert!(contents().contains("The :attribute field is required."));
}

fn reloading_app(root: &Path, debug: bool) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_BASE_PATH", root.to_str().unwrap()),
            ("APP_LOCALE", "es"),
            ("APP_DEBUG", if debug { "true" } else { "false" }),
        ]))
        .create()
}

async fn home(app: &Application) -> String {
    app.scope(async || lang::get("messages.nav.home").to_string()).await
}

#[tokio::test]
async fn debug_mode_reads_changed_translation_files_on_the_next_request() {
    let root = root("reload", &[ES_MESSAGES]);
    let app = reloading_app(&root, true);
    assert_eq!(home(&app).await, "Inicio");

    root.write("lang/es/messages.json", r#"{"nav": {"home": "Página principal"}}"#);
    root.write("lang/es.json", r#"{"Added later": "Añadido después"}"#);

    assert_eq!(home(&app).await, "Página principal");
    assert_eq!(
        app.scope(async || lang::get("Added later").to_string()).await,
        "Añadido después"
    );
}

#[tokio::test]
async fn translation_files_are_read_once_outside_debug_mode() {
    let root = root("no-reload", &[ES_MESSAGES]);
    let app = reloading_app(&root, false);
    assert_eq!(home(&app).await, "Inicio");

    root.write("lang/es/messages.json", r#"{"nav": {"home": "Página principal"}}"#);

    assert_eq!(home(&app).await, "Inicio");
}

#[tokio::test]
async fn a_request_reads_one_version_of_the_translation_files() {
    let root = root("reload-request", &[ES_MESSAGES]);
    let app = reloading_app(&root, true);

    let (before, after) = app
        .scope(async || {
            let before = lang::get("messages.nav.home").to_string();
            root.write("lang/es/messages.json", r#"{"nav": {"home": "Página principal"}}"#);
            (before, lang::get("messages.nav.home").to_string())
        })
        .await;

    assert_eq!((before.as_str(), after.as_str()), ("Inicio", "Inicio"));
    assert_eq!(home(&app).await, "Página principal");
}

#[tokio::test]
async fn an_invalid_edit_in_debug_mode_keeps_the_last_valid_translations_and_reports_why() {
    let (lines, _guard) = crate::support::Lines::capture();
    let root = root("reload-invalid", &[ES_MESSAGES]);
    let app = reloading_app(&root, true);
    assert_eq!(home(&app).await, "Inicio");

    root.write("lang/es/messages.json", r#"{"nav": {"home": "#);

    assert_eq!(home(&app).await, "Inicio");
    assert_eq!(home(&app).await, "Inicio");
    let reports: Vec<_> = lines
        .json()
        .into_iter()
        .filter(|line| line.to_string().contains("translations are invalid"))
        .collect();
    assert_eq!(
        reports.len(),
        1,
        "the error is reported once until the files change: {reports:?}"
    );
    assert!(reports[0].to_string().contains("messages.json"), "{:?}", reports[0]);

    root.write("lang/es/messages.json", r#"{"nav": {"home": "Página principal"}}"#);
    assert_eq!(home(&app).await, "Página principal");
}

#[tokio::test]
async fn the_browsers_accept_language_header_chooses_among_the_translated_locales() {
    let root = root("accept-language", &[EN_MESSAGES, ES_MESSAGES]);
    let app = configure(&root, "en")
        .with_routing(|routing, _| {
            routing.api(|route: &mut Router| {
                route.get("/home", |request: laravel::http::Request| async move {
                    if let Some(locale) = request.preferred_locale(&["en", "es"]) {
                        lang::set_locale(locale);
                    }
                    lang::get("messages.nav.home").to_string()
                });
            });
        })
        .create();
    let home = async |accept: Option<&str>| {
        let request = app.get("/api/home");
        let request = match accept {
            Some(accept) => request.header("Accept-Language", accept),
            None => request,
        };
        request.await.text()
    };

    assert_eq!(home(Some("es-MX,es;q=0.9,en;q=0.8")).await, "Inicio");
    assert_eq!(home(Some("en;q=0.5, es")).await, "Inicio");
    assert_eq!(home(Some("fr-FR, en;q=0.4")).await, "Home");
    assert_eq!(
        home(Some("fr-FR, de")).await,
        "Home",
        "no match keeps the default locale"
    );
    assert_eq!(home(None).await, "Home");
}

#[tokio::test]
async fn a_translation_formatted_on_another_thread_reads_its_requests_locale() {
    let root = root("thread", &[EN_MESSAGES, ES_MESSAGES]);

    let translation = app(&root, "en")
        .scope(async || {
            lang::set_locale(Locale::from_static("es"));
            lang::get("messages.welcome").with("name", "Taylor")
        })
        .await;

    let text = std::thread::spawn(move || translation.to_string()).join().unwrap();
    assert_eq!(text, "Bienvenido, Taylor");
}

#[test]
fn a_translation_created_outside_the_application_reads_as_its_key() {
    assert_eq!(
        lang::get("Hello, :name").with("name", "Dayle").to_string(),
        "Hello, Dayle"
    );
    assert_eq!(lang::choice("one apple|:count apples", 3).to_string(), "3 apples");
}

#[test]
fn a_directory_is_read_for_the_locale_its_whole_name_names() {
    let error = startup_error(&[("lang/es.old/messages.json", r#"{"welcome": "Viejo"}"#)]);

    assert!(matches!(error, StartupError::Translations(_)), "{error:?}");
    assert!(error.to_string().contains("es.old"), "{error}");
}

#[derive(Debug, Deserialize, Serialize, Validate)]
struct Member {
    #[validate(required)]
    name: String,
}

#[derive(Debug, Deserialize, Serialize, Validate)]
#[validate(anyone)]
struct Team {
    #[validate]
    members: Vec<Member>,
}

#[tokio::test]
async fn a_wildcard_attribute_names_every_item_of_a_list() {
    let root = root(
        "wildcard",
        &[(
            "lang/es/validation.json",
            r#"{"required": "El campo :attribute es obligatorio.", "attributes": {"members": {"*": {"name": "nombre del miembro"}}}}"#,
        )],
    );
    let app = configure(&root, "es")
        .with_routing(|routing, _| {
            routing.api(|route: &mut Router| {
                route.post("/teams", |Valid(team): Valid<Team>| async { Json(team) });
            });
        })
        .create();

    let response = app
        .post("/api/teams")
        .json(json!({"members": [{"name": "Taylor"}, {"name": ""}]}))
        .await;

    assert_eq!(
        response.json()["errors"],
        json!({"members.1.name": ["El campo nombre del miembro es obligatorio."]})
    );
}
