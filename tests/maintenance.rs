use std::path::Path;

use laravel::Application;
use laravel::config::Env;
use laravel::http::middleware::PreventRequestsDuringMaintenance;
use laravel::routing::Router;
use laravel::testing::{MakesConsoleRequests, MakesHttpRequests, TestResponse};
use laravel::time::ToSpan;

use crate::support::{TempDir, received_cookie};

const COOKIE: &str = "laravel_maintenance";

fn root(name: &str) -> TempDir {
    TempDir::new(&format!("maintenance-{name}"))
}

fn app(root: &Path) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([("APP_BASE_PATH", root.to_str().unwrap())]))
        .with_middleware(|middleware, _| {
            middleware.replace(PreventRequestsDuringMaintenance::new().except(["health", "webhooks/*"]));
        })
        .with_routing(|routing, _| {
            routing.routes(|route: &mut Router| {
                route.get("/", || async { "home" });
                route.get("/health", || async { "healthy" });
                route.get("/webhooks/stripe", || async { "hook" });
                route.get("/status-page", || async { "status" });
            });
        })
        .create()
}

async fn down(app: &Application, options: &str) {
    app.command(&format!("down {options}")).await.assert_successful();
}

fn bypass(response: &TestResponse) -> String {
    received_cookie(response, COOKIE).expect("the bypass cookie")
}

#[tokio::test]
async fn down_answers_every_request_with_a_503_and_up_restores_the_app() {
    let root = root("down-up");
    let app = app(&root);

    app.get("/").await.assert_ok().assert_see("home");

    app.command("down")
        .await
        .assert_successful()
        .assert_error_output_contains("Application is now in maintenance mode.");
    assert!(root.join("storage/framework/down").exists());
    app.get("/").await.assert_status(503);
    app.get("/nothing-here").await.assert_status(503);

    app.command("up")
        .await
        .assert_successful()
        .assert_error_output_contains("Application is now live.");
    assert!(!root.join("storage/framework/down").exists());
    app.get("/").await.assert_ok().assert_see("home");
}

#[tokio::test]
async fn up_when_already_up_succeeds() {
    let root = root("up-twice");
    let app = app(&root);

    app.command("up")
        .await
        .assert_successful()
        .assert_error_output_contains("Application is already up.");
    app.get("/").await.assert_ok();
}

#[tokio::test]
async fn retry_and_refresh_become_headers() {
    let root = root("headers");
    let app = app(&root);
    down(&app, "--retry 60 --refresh 15").await;

    app.get("/")
        .await
        .assert_status(503)
        .assert_header("retry-after", "60")
        .assert_header("refresh", "15");

    down(&app, "").await;
    app.get("/")
        .await
        .assert_status(503)
        .assert_header_missing("retry-after")
        .assert_header_missing("refresh");
}

#[tokio::test]
async fn status_sets_the_response_status() {
    let root = root("status");
    let app = app(&root);
    down(&app, "--status 418").await;

    app.get("/").await.assert_status(418);
}

#[tokio::test]
async fn the_503_still_carries_security_headers() {
    let root = root("security-headers");
    let app = app(&root);
    down(&app, "").await;

    app.get("/")
        .await
        .assert_status(503)
        .assert_header("x-content-type-options", "nosniff");
}

#[tokio::test]
async fn excepted_paths_stay_available() {
    let root = root("except");
    let app = app(&root);
    down(&app, "").await;

    app.get("/health").await.assert_ok().assert_see("healthy");
    app.get("/health/").await.assert_ok();
    app.get("/webhooks/stripe").await.assert_ok().assert_see("hook");
    app.get("/webhooks").await.assert_status(503);
    app.get("/").await.assert_status(503);
}

#[tokio::test]
async fn the_secret_path_sets_a_bypass_cookie_and_redirects_home() {
    let root = root("secret");
    let app = app(&root);
    down(&app, "--secret abc").await;

    let granted = app.get("/abc").await;
    granted.assert_redirect_to("/").assert_cookie_present(COOKIE);
    let cookie = bypass(&granted);

    app.get("/").await.assert_status(503);
    app.get("/")
        .cookie(COOKIE, &cookie)
        .await
        .assert_ok()
        .assert_see("home");
    app.get("/status-page")
        .cookie(COOKIE, &cookie)
        .await
        .assert_ok()
        .assert_see("status");
}

#[tokio::test]
async fn the_secret_may_be_given_with_slashes() {
    let root = root("secret-slashes");
    let app = app(&root);
    down(&app, "--secret /abc/").await;

    app.get("/abc").await.assert_redirect_to("/");
    app.get("/abc/").await.assert_redirect_to("/");
}

#[tokio::test]
async fn the_status_must_be_an_error_status() {
    let root = root("bad-status");
    let app = app(&root);

    app.command("down --status 42").await.assert_failed();
    app.command("down --status 200").await.assert_failed();
    assert!(!root.join("storage/framework/down").exists());

    root.write("storage/framework/down", r#"{"status": 42}"#);
    app.get("/").await.assert_status(503);
    root.write("storage/framework/down", r#"{"status": 200}"#);
    app.get("/").await.assert_status(503);
}

#[tokio::test]
async fn with_secret_generates_one_and_prints_its_url() {
    let root = root("with-secret");
    let app = app(&root);

    let output = app.command("down --with-secret").await;
    output.assert_successful();
    let secret = std::fs::read_to_string(root.join("storage/framework/down")).unwrap();
    let secret = serde_json::from_str::<serde_json::Value>(&secret).unwrap()["secret"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(secret.len(), 32);
    output.assert_error_output_contains(&format!("/{secret}"));

    app.get(format!("/{secret}")).await.assert_redirect_to("/");
}

#[tokio::test]
async fn secret_and_with_secret_conflict() {
    let root = root("conflict");
    let app = app(&root);

    app.command("down --secret abc --with-secret").await.assert_failed();
    assert!(!root.join("storage/framework/down").exists());
}

#[tokio::test]
async fn without_a_secret_no_path_grants_a_bypass() {
    let root = root("no-secret");
    let app = app(&root);
    down(&app, "").await;

    app.get("/abc").await.assert_status(503);
    app.get("/")
        .cookie(COOKIE, "9999999999.deadbeef")
        .await
        .assert_status(503);
}

#[tokio::test]
async fn forged_malformed_and_wrong_secret_cookies_do_not_bypass() {
    let root = root("forged");
    let app = app(&root);
    down(&app, "--secret abc").await;
    let cookie = bypass(&app.get("/abc").await);
    let (expires, signature) = cookie.split_once('.').unwrap();

    let tampered = format!("{expires}.{}", signature.replace(&signature[..1], "z"));
    let later = format!("{}.{signature}", expires.parse::<u64>().unwrap() + 1000);
    for forged in [
        tampered.as_str(),
        later.as_str(),
        "garbage",
        ".",
        "1.2",
        &format!("{expires}."),
    ] {
        app.get("/").cookie(COOKIE, forged).await.assert_status(503);
    }
    app.get("/").cookie(COOKIE, &cookie).await.assert_ok();
}

#[tokio::test]
async fn the_bypass_cookie_expires_after_twelve_hours() {
    let root = root("expiry");
    let app = app(&root);
    down(&app, "--secret abc").await;
    let cookie = bypass(&app.get("/abc").await);

    app.travel(11.hours());
    app.get("/").cookie(COOKIE, &cookie).await.assert_ok();

    app.travel(2.hours());
    app.get("/").cookie(COOKIE, &cookie).await.assert_status(503);
}

#[tokio::test]
async fn changing_the_secret_invalidates_old_cookies() {
    let root = root("rotate");
    let app = app(&root);
    down(&app, "--secret abc").await;
    let cookie = bypass(&app.get("/abc").await);
    app.get("/").cookie(COOKIE, &cookie).await.assert_ok();

    down(&app, "--secret xyz").await;
    app.get("/").cookie(COOKIE, &cookie).await.assert_status(503);
    app.get("/abc").await.assert_status(503);
    app.get("/xyz").await.assert_redirect_to("/");
}

#[tokio::test]
async fn bringing_the_app_up_and_down_again_without_a_secret_drops_old_cookies() {
    let root = root("redown");
    let app = app(&root);
    down(&app, "--secret abc").await;
    let cookie = bypass(&app.get("/abc").await);

    app.command("up").await.assert_successful();
    down(&app, "").await;
    app.get("/").cookie(COOKIE, &cookie).await.assert_status(503);
}

#[tokio::test]
async fn redirect_sends_every_other_path_to_the_target() {
    let root = root("redirect");
    let app = app(&root);
    down(&app, "--redirect /status-page").await;

    app.get("/").await.assert_redirect_to("/status-page");
    app.get("/anything").await.assert_redirect_to("/status-page");
    // The target answers with the 503, so the redirect doesn't loop.
    app.get("/status-page").await.assert_status(503);
    app.get("/health").await.assert_ok();
}

#[tokio::test]
async fn a_redirect_target_with_a_query_or_host_does_not_loop() {
    let root = root("redirect-query");
    let app = app(&root);

    down(&app, "--redirect /status-page?from=down").await;
    app.get("/").await.assert_redirect_to("/status-page?from=down");
    app.get("/status-page").await.assert_status(503);

    down(&app, "--redirect https://localhost/status-page").await;
    app.get("/").await.assert_redirect_to("https://localhost/status-page");
    app.get("/status-page").await.assert_status(503);
}

#[tokio::test]
async fn the_secret_wins_over_the_redirect() {
    let root = root("redirect-secret");
    let app = app(&root);
    down(&app, "--redirect /status-page --secret abc").await;
    let cookie = bypass(&app.get("/abc").await);

    app.get("/").cookie(COOKIE, &cookie).await.assert_ok();
}

#[tokio::test]
async fn down_twice_converges_on_the_latest_options() {
    let root = root("overwrite");
    let app = app(&root);
    down(&app, "--retry 60 --secret abc --status 500").await;
    down(&app, "--refresh 5").await;

    app.get("/")
        .await
        .assert_status(503)
        .assert_header("refresh", "5")
        .assert_header_missing("retry-after");
    app.get("/abc").await.assert_status(503);
}

#[tokio::test]
async fn an_unparseable_down_file_still_means_down() {
    let root = root("garbage");
    let app = app(&root);
    root.write("storage/framework/down", "this is not json {");

    app.get("/").await.assert_status(503);
    app.get("/health").await.assert_ok();

    app.command("up").await.assert_successful();
    app.get("/").await.assert_ok();
}

#[tokio::test]
async fn an_unreadable_down_file_still_means_down() {
    let root = root("unreadable");
    let app = app(&root);
    // A directory exists but can't be read as a file.
    std::fs::create_dir_all(root.join("storage/framework/down")).unwrap();

    app.get("/").await.assert_status(503);
}

#[tokio::test]
async fn a_request_that_finds_the_file_gone_goes_through() {
    let root = root("race");
    let app = app(&root);
    down(&app, "").await;
    app.get("/").await.assert_status(503);

    std::fs::remove_file(root.join("storage/framework/down")).unwrap();
    app.get("/").await.assert_ok();
}

#[cfg(feature = "minijinja")]
#[tokio::test]
async fn the_503_view_renders_when_the_app_has_one() {
    let root = TempDir::with_files(
        "maintenance-view",
        &[("resources/views/errors/503.html", "<h1>Back soon: {{ status }}</h1>")],
    );
    let app = app(&root);
    down(&app, "").await;

    app.get("/")
        .await
        .assert_status(503)
        .assert_see_html("<h1>Back soon: 503</h1>");
}

#[tokio::test]
async fn the_default_middleware_blocks_while_down_and_passes_when_up() {
    let root = root("defaults");
    let app = Application::configure()
        .replace_env(Env::from_iter([("APP_BASE_PATH", root.to_str().unwrap())]))
        .with_routing(|routing, _| {
            routing.routes(|route: &mut Router| {
                route.get("/", || async { "home" });
            });
        })
        .create();

    app.get("/").await.assert_ok();
    down(&app, "").await;
    app.get("/").await.assert_status(503);
    app.command("up").await.assert_successful();
    app.get("/").await.assert_ok();
}

fn default_app(root: &Path, env: &[(&str, &str)]) -> Application {
    let mut env: Vec<(&str, &str)> = env.to_vec();
    env.push(("APP_BASE_PATH", root.to_str().unwrap()));
    Application::configure()
        .replace_env(env.into_iter().collect::<Env>())
        .with_routing(|routing, _| {
            routing.routes(|route: &mut Router| {
                route.get("/", || async { "home" });
                route.get("/api/users", || async { "users" });
            });
        })
        .create()
}

#[tokio::test]
async fn cross_origin_requests_can_read_the_503() {
    let root = root("cors");
    let app = default_app(&root, &[]);
    down(&app, "--retry 60").await;

    app.get("/api/users")
        .header("origin", "https://spa.example.com")
        .await
        .assert_status(503)
        .assert_header("access-control-allow-origin", "*")
        .assert_header("retry-after", "60");
    app.request(laravel::http::Method::OPTIONS, "/api/users")
        .header("origin", "https://spa.example.com")
        .header("access-control-request-method", "GET")
        .await
        .assert_ok()
        .assert_header("access-control-allow-origin", "*");
}

#[tokio::test]
async fn untrusted_hosts_are_rejected_before_maintenance() {
    let root = root("hosts");
    let app = default_app(&root, &[("APP_ENV", "production"), ("APP_URL", "https://example.com")]);
    down(&app, "--secret abc").await;

    app.get("/abc").header("host", "evil.com").await.assert_status(400);
    app.get("/abc")
        .header("host", "example.com")
        .await
        .assert_redirect_to("/");
}

fn bypass_cookie(response: &TestResponse) -> cookie::Cookie<'static> {
    response
        .headers()
        .get_all(laravel::http::header::SET_COOKIE)
        .iter()
        .filter_map(|value| cookie::Cookie::parse_encoded(value.to_str().ok()?.to_owned()).ok())
        .find(|cookie| cookie.name() == COOKIE)
        .expect("the bypass cookie")
}

#[tokio::test]
async fn the_bypass_cookie_is_http_only_and_lax_and_secure_over_https() {
    let root = root("cookie-attributes");
    let app = app(&root);
    down(&app, "--secret abc").await;

    let cookie = bypass_cookie(&app.get("/abc").await);
    assert_eq!(cookie.http_only(), Some(true));
    assert_eq!(cookie.same_site(), Some(cookie::SameSite::Lax));
    assert_eq!(cookie.path(), Some("/"));
    assert_eq!(cookie.max_age(), Some(cookie::time::Duration::hours(12)));
    assert_ne!(cookie.secure(), Some(true));

    let cookie = bypass_cookie(&app.get("https://localhost/abc").await);
    assert_eq!(cookie.secure(), Some(true));
}

#[tokio::test]
async fn requests_that_want_json_get_a_json_503() {
    let root = root("json");
    let app = default_app(&root, &[]);
    down(&app, "--retry 60").await;

    app.get("/")
        .header("accept", "application/json")
        .await
        .assert_status(503)
        .assert_header("retry-after", "60")
        .assert_json(serde_json::json!({ "message": "Service Unavailable" }));
}
