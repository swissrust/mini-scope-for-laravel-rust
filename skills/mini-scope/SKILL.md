---
name: mini-scope
description: Reads the history of what a Laravel for Rust application did, recorded by the mini-scope-for-laravel-rust package. It keeps every request, queued job, console command, and scheduled task of the last 24 hours, each with its queries, cache and Redis calls, outgoing HTTP requests, emails, log lines, and errors. Use when the user asks about something that already happened, such as "why did that job fail last night", "the checkout returned a 500 a few minutes ago", "what did this request query", "which requests failed today", or "did the scheduled task run", and when setting up, securing, or quieting the /_mini-scope dashboard.
---

# Mini Scope

Mini Scope records what the application did, as single records kept for `MINI_SCOPE_KEEP_HOURS` (24). It reads the spans and events the framework already traces, so nothing has to be added to the application's code.

Reach for it when the question is about one thing that happened: a failed request or job, what a request queried, whether a command ran. It is the wrong tool for:

- numbers over time (p95 per route, error rate, memory, blocked threads): the monitor package;
- the page being worked on right now, with query values and the line of each query: the debugbar, in development;
- visitors and page views: the analytics package;
- values: SQL is recorded with `?`, and addresses, emails, bodies, and headers without their contents. To see a value, log it on purpose (`tracing::info!(order = order.id, "order paid")`), and never log a secret.

## Setup

```rust
// src/app.rs
Application::configure().with_providers(|providers| {
    providers.add(mini_scope::MiniScopeServiceProvider);
})
```

```ini
# Where the application is not local. From `openssl rand -hex 32`.
MINI_SCOPE_TOKEN=<at least 32 random characters>
# For the MCP tools below.
MINI_SCOPE_MCP=true
```

The provider adds the recording, the routes, and an hourly prune itself. The dashboard is at `/_mini-scope`.

## Reading the records

A `Record` has `kind`, `id`, `batch`, `at` (milliseconds since 1970), `duration_ms`, `failed`, `title`, and `fields`. Kinds: `request`, `command`, `job`, `schedule`, `exception`, `log`, `query`, `http`, `mail`, `sms`, `cache`, `redis`. A request, command, job, or scheduled task starts a batch: its `batch` is its own `id`, and everything it did carries that ID as `batch`. Work inside other work joins that batch: a job on the `sync` connection belongs to the request that dispatched it, and the tasks of `schedule:run` belong to that command.

| Kind | `title` | Useful `fields` |
| --- | --- | --- |
| `request` | `POST /checkout` | `status`, `route`, `method`, `path`, `request_id` |
| `job` | The job's name, `app::jobs::SendNewsletter` | `queue`, `connection`, `attempt`, `job_id` |
| `command` | `reports:send` | `process.exit.code` |
| `schedule` | The task's description | |
| `exception` | The error's message | `chain` (its causes), `location` (`src/jobs/send_newsletter.rs:21:13`), `status` |
| `log` | The message | `level`, `target`, and the line's own fields |
| `query` | The SQL, with `?` for values | `db.operation.name`, `db.collection.name` (the table) |
| `http` | `POST https://api.stripe.com/v1/payment_intents` | `status`, `method`, `url`, `server.address` |

`failed` is true for:

- a request answered with a `5xx`. A `4xx` request is not failed: search for its path or status;
- a command that returned an error, a failed job attempt, and a failed scheduled task;
- a query the database refused, and an outgoing request answered with a `4xx` or `5xx` or not at all, both even when the code handled the error;
- every `exception`, and a log line at `error`.

The framework logs each error it reports, so one error is two records: the `exception`, and a `log` at `error` with the same message and the target `laravel::errors`.

**As an agent**, when the application has `mcp-for-laravel-rust` and `MINI_SCOPE_MCP=true`:

| Tool | Arguments | Returns |
| --- | --- | --- |
| `mini_scope_records` | `kind`, `search`, `failed` (boolean), `limit` (20, at most 100); all optional | `records`, newest first |
| `mini_scope_record` | `id`, from the list | `record`, and `batch`: everything in the same request, job, command, or task, oldest first |

A caller with its own token needs the ability `mini-scope.read`. If the tools are missing, `MINI_SCOPE_MCP` is off: ask the user before turning it on, since log lines can hold what users entered.

**From code**, newest first, 50 unless a `limit` is set (at most 2000):

```rust
use mini_scope::{Filter, Kind};

let failed_jobs = mini_scope::records(Filter::of(Kind::Job).failed()).await?;
let checkouts = mini_scope::records(Filter::of(Kind::Request).search("/checkout").limit(200)).await?;

if let Some(request) = checkouts.first() {
    let what_it_did = mini_scope::records(Filter::all().batch(&request.id)).await?;
}
```

Other filters: `.work()` (only what starts a batch), `.before(id)` (older than a record, for the next page). `search` looks through titles and fields, whatever the case.

**From the terminal**: `laravel mini-scope:status` (records and failures per kind), `laravel mini-scope:prune` (delete what is too old), `laravel mini-scope:clear` (delete everything; ask first).

**Over HTTP**, with `Authorization: Bearer $MINI_SCOPE_TOKEN`: `GET /_mini-scope/api/records?kind=request&q=checkout&failed=true&limit=50&before=<id>` answers `records` and `next` (the `before` of the next page, or `null`); `GET /_mini-scope/api/records/{id}` answers `record` and `batch`; `GET /_mini-scope/api/stats` answers `counts` with `total` and `failed` per kind.

## Answering "why did it fail" and "why was it slow"

1. Find the work. `mini_scope_records` with `failed: true` and a `kind` (`request`, `job`, `command`, `schedule`), or with `search` set to the path or the job's name.
2. Read it with `mini_scope_record`. In the `batch`, the `exception` record has the message, `chain`, and `location`; the `log` records say what the code said before it; `query` and `http` records are what it did and waited for.
3. For a slow one, compare the `duration_ms` of the batch's records with the request's own. One long `http` or `query` record is the wait. Many `query` records with the same title are an N+1: load the relationship up front. Little time in any record means the handler itself computed.
4. Nothing found: the record may be older than `MINI_SCOPE_KEEP_HOURS`, its kind or path may be ignored, or it ran on another server that doesn't share `storage/`.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MINI_SCOPE_ENABLED` | `true` | Off, nothing is registered and `mini_scope::records` fails |
| `MINI_SCOPE_TOKEN` | | The dashboard's token. Shorter than 32 characters opens nothing |
| `MINI_SCOPE_ALLOW` | | Addresses and networks that may open the dashboard: `203.0.113.7, 10.0.0.0/8` |
| `MINI_SCOPE_KEEP_HOURS` | `24` | How long records are kept |
| `MINI_SCOPE_IGNORE` | | Kinds not recorded: `cache, redis` |
| `MINI_SCOPE_IGNORE_PATHS` | `/_debugbar*, /_monitor*, /up, /build/*, /favicon.ico` | Request paths not recorded, `*` for anything |
| `MINI_SCOPE_LOG_LEVEL` | `info` | Lowest level of log lines recorded: `error`, `warn`, `info`, `debug` |
| `MINI_SCOPE_STORAGE` | `mini-scope` | Directory under `storage/`, or `memory` |
| `MINI_SCOPE_MCP` | `false` | Whether the two MCP tools are registered |

## Mistakes to avoid

- Without a token the records are readable only with `APP_DEBUG=true` and `APP_ENV` `local` or `testing`, asked for at `localhost`, a name ending in `.localhost`, an IP address, or the host of `APP_URL`. Under another name the page loads and the records answer `401`. Don't turn on `APP_DEBUG` in production to open it: set `MINI_SCOPE_TOKEN`.
- Don't put the token in a URL. The endpoints read it as a bearer token only.
- Don't weaken the checks or widen `MINI_SCOPE_ALLOW` to "make it work": the records hold what users did.
- Setting `MINI_SCOPE_IGNORE_PATHS` replaces the default list. Repeat the defaults you still want.
- Ignoring a kind of work ignores what it did too: with `MINI_SCOPE_IGNORE=command`, the queries of commands are gone as well.
- `serve`, `queue:work`, and ticks are not recorded themselves; the requests and jobs they run are. Requests to `/_mini-scope*` never are.
- A batch keeps at most 2000 records and long values are cut, so a job that loops is not complete.
- On a busy application, `MINI_SCOPE_IGNORE=cache, redis` and `MINI_SCOPE_LOG_LEVEL=warn` take most of the volume away.

## Testing

In the `testing` environment records are kept in memory, and only once the test starts logging, which the framework allows once in a test binary. Put the assertions that need records into one test per binary:

```rust
use laravel::testing::prelude::*;
use mini_scope::{Filter, Kind};

#[laravel::test]
async fn the_order_page_runs_two_queries(app: Application) {
    let _logging = app.init_logging().expect("logging starts once in this test binary");

    app.get("/orders/7").await.assert_ok();

    let queries = mini_scope::records(Filter::of(Kind::Query)).await.unwrap();
    assert_eq!(queries.len(), 2);
}
```

A job run with `app.job(..)` is recorded, but a failing test attempt is not flagged `failed`. Dispatch the job to assert on that.

See the README for what is never recorded, who can see the dashboard, and storage.
