mod common;

use laravel::testing::prelude::*;

use common::TOKEN;

fn create() -> Application {
    common::configure(&[]).create()
}

fn guarded() -> Application {
    common::configure(&[("APP_DEBUG", "false"), ("MINI_SCOPE_TOKEN", TOKEN)]).create()
}

fn closed() -> Application {
    common::configure(&[("APP_DEBUG", "false")]).create()
}

fn with_a_short_token() -> Application {
    common::configure(&[("APP_DEBUG", "false"), ("MINI_SCOPE_TOKEN", "short")]).create()
}

fn for_the_office() -> Application {
    common::configure(&[
        ("APP_DEBUG", "false"),
        ("MINI_SCOPE_TOKEN", TOKEN),
        ("MINI_SCOPE_ALLOW", "203.0.113.0/24"),
    ])
    .create()
}

fn turned_off() -> Application {
    common::configure(&[("MINI_SCOPE_ENABLED", "false")]).create()
}

#[laravel::test(app = create)]
async fn the_page_holds_no_records_and_may_not_be_framed(app: Application) {
    app.get("/orders/7").await.assert_ok();

    let page = app.get("/_mini-scope").await;
    page.assert_ok()
        .assert_header("x-frame-options", "DENY")
        .assert_header("cache-control", "no-store");
    assert!(!page.text().contains("/orders/7"));
}

#[laravel::test(app = guarded)]
async fn elsewhere_the_records_need_the_token(app: Application) {
    app.get("/orders/7").await.assert_ok();

    app.get("/_mini-scope").await.assert_ok();
    app.get("/_mini-scope/api/records")
        .await
        .assert_unauthorized();
    app.get("/_mini-scope/api/records")
        .header("authorization", "Bearer wrong")
        .await
        .assert_unauthorized();
    app.get("/_mini-scope/api/stats")
        .await
        .assert_unauthorized();

    app.get("/_mini-scope/api/records")
        .header("authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok();
}

#[laravel::test(app = closed)]
async fn without_a_token_there_is_no_dashboard(app: Application) {
    app.get("/_mini-scope").await.assert_not_found();
    app.get("/_mini-scope/api/records").await.assert_not_found();
}

#[laravel::test(app = with_a_short_token)]
async fn a_token_that_can_be_guessed_opens_nothing(app: Application) {
    app.get("/_mini-scope").await.assert_not_found();
    app.get("/_mini-scope/api/records")
        .header("authorization", "Bearer short")
        .await
        .assert_not_found();
}

#[laravel::test(app = for_the_office)]
async fn the_dashboard_can_be_limited_to_addresses(app: Application) {
    let token = format!("Bearer {TOKEN}");

    app.get("/_mini-scope")
        .with_ip([203, 0, 113, 9])
        .await
        .assert_ok();
    app.get("/_mini-scope/api/stats")
        .header("authorization", &token)
        .with_ip([203, 0, 113, 9])
        .await
        .assert_ok();
    app.get("/_mini-scope")
        .with_ip([198, 51, 100, 9])
        .await
        .assert_not_found();
    app.get("/_mini-scope/api/stats")
        .header("authorization", &token)
        .with_ip([198, 51, 100, 9])
        .await
        .assert_not_found();
}

#[laravel::test(app = turned_off)]
async fn turned_off_it_registers_nothing(app: Application) {
    app.get("/orders/7").await.assert_ok();
    app.get("/_mini-scope").await.assert_not_found();
}

#[laravel::test(app = create)]
async fn agents_get_no_tools_unless_asked_for(app: Application) {
    app.command("mcp:tools")
        .await
        .assert_successful()
        .assert_output_missing("mini_scope_records");
}

#[laravel::test(app = create)]
async fn without_a_token_the_records_are_only_read_under_the_application_s_own_names(
    app: Application,
) {
    app.get("/_mini-scope/api/stats").await.assert_ok();
    app.get("/_mini-scope/api/stats")
        .header("host", "localhost:8000")
        .await
        .assert_ok();

    // A page that points its own name at this machine, and one that asks from its own site.
    app.get("/_mini-scope/api/stats")
        .header("host", "attacker.example")
        .await
        .assert_unauthorized();
    app.get("/_mini-scope/api/records")
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_unauthorized();
    app.get("/_mini-scope/api/records")
        .header("origin", "https://attacker.example")
        .await
        .assert_unauthorized();
}
