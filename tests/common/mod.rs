#![allow(dead_code)]

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Json;
use laravel::testing::prelude::*;
use mini_scope::MiniScopeServiceProvider;
use serde_json::Value;

pub const TOKEN: &str = "scope-scope-scope-scope-scope-scope";

pub fn configure(envs: &[(&'static str, &'static str)]) -> ApplicationBuilder {
    let mut all = vec![("APP_DEBUG", "true"), ("DB_CONNECTION", "sqlite")];
    all.extend_from_slice(envs);

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(all)
        .with_config(|config, _| {
            config.section_mut::<Database>().add_connection(
                "sqlite",
                ConnectionConfig::new("sqlite::memory:".to_owned()),
            );
        })
        .with_providers(|providers| {
            providers.add(MiniScopeServiceProvider);
            providers.add(mcp::McpServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/orders/{order}", order);
                route.get("/failing", failing);
                route.get("/up", up);
            });
        })
}

async fn order() -> laravel::Result<Json<i64>> {
    let one = db::query!("SELECT CAST(1 AS BIGINT)")
        .scalar::<i64>()
        .await?;
    tracing::info!(order = 7, "order shown");

    Ok(Json(one.unwrap_or_default()))
}

async fn failing() -> laravel::Result<&'static str> {
    Err(laravel::Error::msg("the payment gateway timed out"))
}

async fn up() -> &'static str {
    "up"
}

pub async fn records(app: &Application, query: &str) -> Vec<Value> {
    let page: Value = app
        .get(format!("/_mini-scope/api/records{query}"))
        .await
        .assert_ok()
        .json();

    page["records"].as_array().expect("records").clone()
}

pub fn titles(records: &[Value]) -> Vec<&str> {
    records
        .iter()
        .map(|record| record["title"].as_str().unwrap_or_default())
        .collect()
}
