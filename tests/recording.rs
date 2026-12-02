mod common;

use laravel::testing::prelude::*;
use serde_json::Value;

use common::{records, titles};

fn create() -> Application {
    common::configure(&[]).create()
}

/// One test, because logging starts once in a test binary and belongs to one application.
#[laravel::test(app = create)]
async fn what_the_application_does_is_recorded(app: Application) {
    let _logging = app
        .init_logging()
        .expect("logging starts once in this test binary");

    a_request_is_recorded_with_what_it_did(&app).await;
    clear(&app).await;
    a_failed_request_is_recorded_with_its_error(&app).await;
    clear(&app).await;
    records_are_searched_and_paged(&app).await;
    clear(&app).await;
    its_own_requests_and_ignored_paths_are_not_recorded(&app).await;
    the_records_are_counted_on_the_command_line(&app).await;
}

async fn clear(app: &Application) {
    app.command("mini-scope:clear").await.assert_successful();
}

async fn a_request_is_recorded_with_what_it_did(app: &Application) {
    app.get("/orders/7").await.assert_ok();

    let requests = records(app, "?kind=request").await;
    assert_eq!(titles(&requests), ["GET /orders/7"]);
    assert_eq!(requests[0]["failed"], false);
    assert_eq!(requests[0]["fields"]["status"], 200);
    assert_eq!(requests[0]["fields"]["route"], "/orders/{order}");
    assert!(requests[0]["duration_ms"].as_f64().is_some());

    let id = requests[0]["id"].as_str().expect("an id");
    let detail: Value = app
        .get(format!("/_mini-scope/api/records/{id}"))
        .await
        .assert_ok()
        .json();
    let batch = detail["batch"].as_array().expect("a batch");
    let kinds: Vec<&str> = batch
        .iter()
        .map(|record| record["kind"].as_str().unwrap_or_default())
        .collect();

    assert_eq!(detail["record"]["id"], id);
    assert!(kinds.contains(&"query"), "{kinds:?}");
    assert!(kinds.contains(&"log"), "{kinds:?}");
    assert!(batch.iter().all(|record| record["batch"] == id));

    let query = batch
        .iter()
        .find(|record| record["kind"] == "query")
        .expect("a query");
    assert!(
        query["title"]
            .as_str()
            .is_some_and(|sql| sql.contains("SELECT")),
        "{query}"
    );
    let log = batch
        .iter()
        .find(|record| record["title"] == "order shown")
        .expect("the log line");
    assert_eq!(log["fields"]["order"], 7);
    assert_eq!(log["fields"]["level"], "info");
}

async fn a_failed_request_is_recorded_with_its_error(app: &Application) {
    app.get("/failing").await.assert_status(500);
    app.get("/orders/7").await.assert_ok();

    let failed = records(app, "?kind=request&failed=true").await;
    assert_eq!(titles(&failed), ["GET /failing"]);
    assert_eq!(failed[0]["fields"]["status"], 500);

    let exceptions = records(app, "?kind=exception").await;
    assert_eq!(titles(&exceptions), ["the payment gateway timed out"]);
    assert_eq!(exceptions[0]["batch"], failed[0]["id"]);
    assert_eq!(exceptions[0]["fields"]["status"], 500);
}

async fn records_are_searched_and_paged(app: &Application) {
    for order in 1..=3 {
        app.get(format!("/orders/{order}")).await.assert_ok();
    }

    assert_eq!(
        titles(&records(app, "?kind=request&q=ORDERS/2").await),
        ["GET /orders/2"]
    );

    let first: Value = app
        .get("/_mini-scope/api/records?kind=request&limit=2")
        .await
        .assert_ok()
        .json();
    assert_eq!(
        titles(first["records"].as_array().expect("records")),
        ["GET /orders/3", "GET /orders/2"]
    );
    let next = first["next"].as_str().expect("a next page");
    let second: Value = app
        .get(format!(
            "/_mini-scope/api/records?kind=request&limit=2&before={next}"
        ))
        .await
        .assert_ok()
        .json();
    assert_eq!(
        titles(second["records"].as_array().expect("records")),
        ["GET /orders/1"]
    );
    assert_eq!(second["next"], Value::Null);

    // Without what they did, the requests are all there is.
    assert_eq!(records(app, "?work=true").await.len(), 3);
    assert!(records(app, "").await.len() > 3);

    let stats: Value = app.get("/_mini-scope/api/stats").await.assert_ok().json();
    assert_eq!(stats["counts"]["request"]["total"], 3);
    assert_eq!(stats["counts"]["request"]["failed"], 0);
    assert_eq!(stats["kinds"][0], "request");
}

async fn its_own_requests_and_ignored_paths_are_not_recorded(app: &Application) {
    app.get("/up").await.assert_ok();
    app.get("/_mini-scope").await.assert_ok();
    app.get("/_mini-scope/api/stats").await.assert_ok();

    assert!(records(app, "").await.is_empty());
}

async fn the_records_are_counted_on_the_command_line(app: &Application) {
    app.get("/orders/7").await.assert_ok();

    app.command("mini-scope:status")
        .await
        .assert_successful()
        .assert_output_contains("request");
    app.command("mini-scope:clear").await.assert_successful();

    assert!(records(app, "").await.is_empty());
}
