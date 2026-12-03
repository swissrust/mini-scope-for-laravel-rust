//! What AI agents can read of the records, through the application's MCP server. Only with
//! `MINI_SCOPE_MCP=true`.

use mcp::Tool;
use serde_json::json;

use crate::record::Kind;
use crate::store::{Filter, Store};

pub(crate) fn register() {
    mcp::register(
        Tool::new(
            "mini_scope_records",
            "Lists what the application did lately, newest first: requests, commands, jobs, scheduled tasks, \
             exceptions, log lines, queries, outgoing HTTP requests, mail, cache and Redis calls. Use it to find \
             what failed, what was slow, or what happened around a time. Each record has an `id` to read it in \
             full with `mini_scope_record`.",
        )
        .optional_text(
            "kind",
            "Only this kind: request, command, job, schedule, exception, log, query, http, mail, sms, cache, redis.",
        )
        .optional_text("search", "Only records that contain this text, such as a path, a job's name, or a table.")
        .flag("failed", "Only records that failed.")
        .optional_number("limit", "How many records, 20 unless said otherwise, at most 100.")
        .requires("mini-scope.read")
        .handle(|arguments| async move {
            let store = store().await?;
            let limit = arguments["limit"].as_u64().map_or(20, |limit| limit.clamp(1, 100));
            let mut filter = Filter::all()
                .limit(usize::try_from(limit).unwrap_or(20))
                .search(arguments["search"].as_str().unwrap_or_default());
            filter.kind = match arguments["kind"].as_str().filter(|kind| !kind.is_empty()) {
                Some(kind) => Some(Kind::of(kind).ok_or_else(|| format!("There is no kind `{kind}`."))?),
                None => None,
            };
            filter.only_failed = arguments["failed"].as_bool().unwrap_or(false);

            Ok(json!({ "records": store.list(filter).await }))
        }),
    );

    mcp::register(
        Tool::new(
            "mini_scope_record",
            "Reads one record in full, with everything that happened in the same request, job, command, or \
             scheduled task, oldest first: its queries, outgoing requests, log lines, and errors.",
        )
        .text("id", "The record's ID, from `mini_scope_records`.")
        .requires("mini-scope.read")
        .handle(|arguments| async move {
            let store = store().await?;
            let id = arguments["id"].as_str().unwrap_or_default();
            let record = store.find(id).await.ok_or_else(|| format!("There is no record `{id}`."))?;

            let mut batch = match &record.batch {
                Some(batch) => store.list(Filter::all().batch(batch).limit(500)).await,
                None => Vec::new(),
            };
            batch.sort_by(|a, b| a.id.cmp(&b.id));

            Ok(json!({ "record": record, "batch": batch }))
        }),
    );
}

async fn store() -> Result<Store, String> {
    let store = laravel::container::resolve::<Store>()
        .await
        .map_err(|error| error.to_string())?;

    Ok((*store).clone())
}
