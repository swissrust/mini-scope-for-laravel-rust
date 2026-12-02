use laravel::testing::prelude::*;
use mini_scope::MiniScopeServiceProvider;
use serde_json::{Value, json};

const TOKEN: &str = "scope-scope-scope-scope-scope-scope";

fn for_agents() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_DEBUG", "true"),
            ("MINI_SCOPE_MCP", "true"),
            ("MCP_TOKEN", TOKEN),
        ])
        .with_providers(|providers| {
            providers.add(MiniScopeServiceProvider);
            providers.add(mcp::McpServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/failing", failing);
            });
        })
        .create()
}

async fn failing() -> laravel::Result<&'static str> {
    Err(laravel::Error::msg("the payment gateway timed out"))
}

#[laravel::test(app = for_agents)]
async fn an_agent_reads_what_failed(app: Application) {
    let _logging = app
        .init_logging()
        .expect("logging starts once in this test binary");
    app.get("/failing").await.assert_status(500);

    let call = |name: &str, arguments: Value| {
        app.post("/api/mcp")
            .header("authorization", format!("Bearer {TOKEN}"))
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": arguments } }))
    };

    let listed: Value = call(
        "mini_scope_records",
        json!({ "kind": "request", "failed": true }),
    )
    .await
    .assert_ok()
    .json();
    let record = &listed["result"]["structuredContent"]["records"][0];
    assert_eq!(record["title"], "GET /failing");

    let read: Value = call("mini_scope_record", json!({ "id": record["id"] }))
        .await
        .assert_ok()
        .json();
    let batch = read["result"]["structuredContent"]["batch"]
        .as_array()
        .expect("a batch");
    assert!(batch.iter().any(|record| record["kind"] == "exception"));

    let unknown: Value = call("mini_scope_records", json!({ "kind": "nonsense" }))
        .await
        .assert_ok()
        .json();
    assert_eq!(unknown["result"]["isError"], true);
    assert!(mcp::skills().iter().any(|(name, _)| name == "mini-scope"));
}
