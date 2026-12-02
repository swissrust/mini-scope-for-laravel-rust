---
name: mini-scope
description: Finds out what a Laravel for Rust application did, with the mini-scope-for-laravel-rust package: which requests, jobs, commands, and scheduled tasks ran, which failed, and the queries, outgoing HTTP requests, emails, log lines, and errors of each. Use when debugging something that already happened ("why did that job fail last night", "what did this request query"), or when setting up or securing the Mini Scope dashboard.
---

# Mini Scope

Mini Scope records what the application did and keeps it for `MINI_SCOPE_KEEP_HOURS` (24). The dashboard is at `/_mini-scope`.

## Reading the records

From code, newest first:

```rust
use mini_scope::{Filter, Kind};

let failed_jobs = mini_scope::records(Filter::of(Kind::Job).failed()).await?;
let around_orders = mini_scope::records(Filter::all().search("/orders").limit(100)).await?;
let of_one_request = mini_scope::records(Filter::all().batch(&request.id)).await?;
```

- A `Record` has `kind`, `id`, `batch`, `at` (ms since 1970), `duration_ms`, `failed`, `title`, and `fields`.
- Kinds: `request`, `command`, `job`, `schedule`, `exception`, `log`, `query`, `http`, `mail`, `sms`, `cache`, `redis`.
- A request, command, job, or scheduled task starts a batch. Everything it did has its ID as `batch`.

From the command line: `laravel mini-scope:status`, `laravel mini-scope:prune`, `laravel mini-scope:clear`.

As an agent, with `mcp-for-laravel-rust` registered and `MINI_SCOPE_MCP=true`: `mini_scope_records` (filters: `kind`, `search`, `failed`, `limit`) and `mini_scope_record` (one record with its batch). Start with `mini_scope_records` and `failed: true`.

## Debugging with it

1. Find the work that went wrong: `Filter::of(Kind::Request).failed()`, or search for its path or the job's name.
2. Read its batch. The `exception` record has the error with its chain and location, `log` records what the code said, `query` and `http` records what it waited for.
3. Slow work: sort the batch by `duration_ms`. Many near-identical `query` records in one batch are an N+1.

What is not there: query values, URL query values, email recipients, subjects and bodies, request and response bodies, and headers. Laravel leaves them out of what it traces, and Mini Scope records only that. If you need a value, log it on purpose, and never log secrets.

## Setting it up

```rust
providers.add(mini_scope::MiniScopeServiceProvider);
```

- Locally (`APP_DEBUG=true` and `APP_ENV=local`), the dashboard is open.
- Anywhere else it needs `MINI_SCOPE_TOKEN` (at least 32 characters, `openssl rand -hex 32`). Without it, `/_mini-scope` is a 404.
- Limit it to addresses with `MINI_SCOPE_ALLOW=203.0.113.7, 10.0.0.0/8`.
- Never suggest putting the token in a URL, and never weaken these checks to "make it work": the records hold what users did.
- Too much noise or volume: `MINI_SCOPE_IGNORE=cache, redis`, `MINI_SCOPE_IGNORE_PATHS`, `MINI_SCOPE_LOG_LEVEL=warn`.
- In tests, records are kept in memory, and only once the test calls `app.init_logging()`.
