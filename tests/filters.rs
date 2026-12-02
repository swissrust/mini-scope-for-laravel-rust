mod common;

use laravel::testing::prelude::*;

use common::{records, titles};

fn without_queries() -> Application {
    common::configure(&[
        ("MINI_SCOPE_IGNORE", "query, cache"),
        ("MINI_SCOPE_LOG_LEVEL", "warn"),
    ])
    .create()
}

#[laravel::test(app = without_queries)]
async fn kinds_and_quiet_log_lines_can_be_left_out(app: Application) {
    let _logging = app
        .init_logging()
        .expect("logging starts once in this test binary");

    app.get("/orders/7").await.assert_ok();

    let all = records(&app, "").await;
    assert_eq!(titles(&all), ["GET /orders/7"]);
}
