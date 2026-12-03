# Mini Scope for Laravel Rust

[![Tests](https://github.com/swissrust/mini-scope-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/mini-scope-for-laravel-rust/actions/workflows/tests.yml)
[![Crates.io](https://img.shields.io/crates/v/mini-scope-for-laravel-rust.svg)](https://crates.io/crates/mini-scope-for-laravel-rust)
[![Docs](https://docs.rs/mini-scope-for-laravel-rust/badge.svg)](https://docs.rs/mini-scope-for-laravel-rust)
[![License](https://img.shields.io/crates/l/mini-scope-for-laravel-rust.svg)](LICENSE.md)

A searchable history of what your [Laravel for Rust](https://laravel.com/rust) application did.

Mini Scope writes down every request, queued job, console command, and scheduled task, and what each of them did on the way: its queries, cache and Redis calls, outgoing HTTP requests, emails, log lines, and errors. When a customer says "it didn't work at about three", you open the dashboard and look.

![The dashboard: a list of requests and commands, and one request opened with its queries](https://raw.githubusercontent.com/swissrust/mini-scope-for-laravel-rust/main/art/dashboard.png)

It is what [Laravel Telescope](https://laravel.com/docs/telescope) is for PHP, in small: one provider, no database tables, no build step.

Say a customer writes that the checkout failed a few minutes ago. You search for `/checkout`, tick **failed only**, and click the request. It is shown with everything it did, in order:

```text
REQUEST    500    POST /checkout                                    1.84 s
QUERY             select * from `carts` where `id` = ?              2.0 ms
HTTP       500    POST https://api.stripe.com/v1/payment_intents    1.80 s
LOG        error  payment failed
EXCEPTION  500    the payment gateway failed
LOG        error  the payment gateway failed
```

The request spent its time in one outgoing call, which Stripe answered with a `500`. Click the exception and its `location` names the line: `src/http/handlers/checkout.rs:41:20`. Click the first log line and you see the fields your code logged with it, here `order: 7`. The last line is Laravel's own log entry for the error. The SQL is as SQLite writes it, with every value replaced by `?`.

The same from code, or from a coding agent through its [tools](#ai-agents):

```rust
use mini_scope::{Filter, Kind};

let failed = mini_scope::records(Filter::of(Kind::Request).failed().search("/checkout")).await?;
let what_it_did = mini_scope::records(Filter::all().batch(&failed[0].id)).await?;
```

What you gain over reading the log file:

- **Things are tied together.** A log file has the error. It doesn't have the three queries and the outgoing request that came before it in the same request, and it can't be asked for "the failed jobs of last night".
- **Nothing to add to your code.** Mini Scope reads what the framework already traces, so queries, cache calls, outgoing requests, and emails are recorded without a line from you.
- **Safe to leave on.** Query values, recipients, bodies, and headers are [never recorded](#what-is-not-recorded), and the dashboard answers nobody without a [token](#who-can-see-it).

It keeps single records for a day, not numbers for a month, and each record costs a line written to a file. Pick by the question you have:

| Your question | Package | Where it runs |
| --- | --- | --- |
| Why is the page I am working on slow, and which line is it? | [Debugbar](https://github.com/swissrust/debugbar-for-laravel-rust) | Development: one request in depth |
| What did the application do at about three, and why did that job fail? | **Mini Scope** | Development and production: every request, job, and command of the last 24 hours |
| Is the application getting slower, blocking its threads, or leaking memory? | [Monitor](https://github.com/swissrust/monitor-for-laravel-rust) | Production: numbers per minute and per route |
| How many people visit, from where, and which pages do they read? | [Analytics](https://github.com/swissrust/analytics-for-laravel-rust) | Production: visitors, not requests |

## Installation

```sh
cargo add mini-scope-for-laravel-rust
```

Register the provider in `src/app.rs`:

```rust
use laravel::Application;

Application::configure().with_providers(|providers| {
    providers.add(mini_scope::MiniScopeServiceProvider);
})
```

Start the application and open `/_mini-scope`.

## What is recorded

| Kind | What | With |
| --- | --- | --- |
| `request` | Every HTTP request | method, path, route, status, duration |
| `command` | Every console command | name, exit code, duration |
| `job` | Every attempt of a queued job | name, queue, connection, attempt, duration |
| `schedule` | Every scheduled task | description, duration |
| `exception` | Every error that was reported | message, chain of causes, location, status |
| `log` | Every log line at `info` or above | message, level, target, fields |
| `query` | Every database query | SQL, operation, table, duration |
| `http` | Every outgoing HTTP request | method, address, status, duration |
| `mail` | Every email rendered or sent | mailable, mailer, transport, duration |
| `sms` | Every SMS sent | duration |
| `cache` | Every cache operation | operation, key, store, hit or miss |
| `redis` | Every Redis command | command, duration |

A request, command, job, or scheduled task starts a **batch**. Everything that happens inside of it belongs to the batch, so the dashboard shows a request together with its queries and log lines, and a query together with the request it ran in. Work that runs inside other work joins that batch instead of starting one: a job on the `sync` connection belongs to the request that dispatched it, and the tasks `schedule:run` runs belong to that command.

Laravel logs every error it reports, so a reported error shows up twice: as an `exception` record, and as a `log` record at `error` with the same message.

Long-running commands, such as `serve` and `queue:work`, are not recorded themselves; the requests and jobs they run are. Ticks aren't recorded.

### What counts as failed

Every record has a `failed` flag. The dashboard's **failed only** and `Filter::failed()` read it.

| Kind | Failed when |
| --- | --- |
| `request` | The answer is a `5xx`, with or without an error. A `4xx` is not a failure |
| `command` | The command returned an error |
| `job` | The attempt failed, including an attempt that will be retried |
| `schedule` | The task failed |
| `query` | The database returned an error, even when your code handled it |
| `http` | The answer is a `4xx` or `5xx`, or there was no answer, even when your code handled it |
| `exception` | Always |
| `log` | The level is `error` |
| `mail`, `sms`, `cache`, `redis` | Laravel marked the operation as failed |

### What is not recorded

Mini Scope reads the spans and events Laravel emits for [tracing](https://laravel.com/rust/docs/tracing), and so it gets what Laravel decided is safe to put there:

- SQL with every value replaced by `?`.
- Addresses of outgoing requests with their query values redacted.
- Emails without recipients, subjects, or bodies. SMS without numbers.
- No request or response bodies, no headers, no cookies, no session.

Log lines are recorded as your code wrote them, and paths and cache keys as they are, with one exception: a part of the path whose route parameter is named like a secret, such as the `{token}` of a password reset link, is recorded as `********`. Don't put secrets anywhere else in them.

## Who can see it

The records tell what your users did. Nobody sees them unless you let them in.

| Where | The dashboard |
| --- | --- |
| Locally: `APP_DEBUG=true` and `APP_ENV` is `local` or `testing`, asked for at `localhost`, a name ending in `.localhost`, an IP address, or the host of `APP_URL` | Open |
| Locally, asked for under any other name, or by a page of another site | The page loads, and shows no records: `401` |
| Anywhere else, without `MINI_SCOPE_TOKEN` | Not there: `404` |
| Anywhere else, with `MINI_SCOPE_TOKEN` | Asks for the token |

Create a token and set it where the application runs:

```sh
openssl rand -hex 32
```

```ini
MINI_SCOPE_TOKEN=4f6c…
MINI_SCOPE_ALLOW=203.0.113.7, 10.0.0.0/8
```

- A token shorter than 32 characters opens nothing, and a warning is logged.
- `MINI_SCOPE_ALLOW` limits the dashboard to addresses and networks, such as your office or VPN. From anywhere else it is a `404`, with or without the token. Behind a proxy, configure Laravel's trusted proxies, or every request seems to come from the proxy.
- `APP_DEBUG=true` alone never opens it. It gets left on.
- The page itself holds no records. It asks for them with the token as a bearer token, which it keeps for the browser tab only. The token is never part of an address, so it doesn't end up in logs or in the browser's history.
- The page can't be framed, loads nothing from other sites, and writes every recorded text as text, never as HTML.
- There is no way to change or delete anything over HTTP.
- On disk, only the application's user can read the records (`0600`).

Serve it over HTTPS only.

## The dashboard

- **Activity** lists requests, commands, jobs, and scheduled tasks. The other entries list one kind each, and **Everything** all of them.
- Search looks through titles and fields: a path, a table, a job's name, a status, an ID. Press `/` to search.
- **failed only** shows [what failed](#what-counts-as-failed): `5xx` requests, failed jobs, commands and tasks, failed queries and outgoing requests, errors, and `error` log lines.
- Click a record to see its fields and its batch, with a bar for when each thing happened and how long it took.
- The address of an open record is a link to it.
- **live** refreshes the first page every three seconds.

It follows your system's light or dark mode.

## Configuration

| Variable | Default | |
| --- | --- | --- |
| `MINI_SCOPE_ENABLED` | `true` | Off, the provider registers nothing |
| `MINI_SCOPE_TOKEN` | | The dashboard's token, at least 32 characters |
| `MINI_SCOPE_ALLOW` | | The addresses and networks that may open the dashboard |
| `MINI_SCOPE_KEEP_HOURS` | `24` | How long records are kept |
| `MINI_SCOPE_IGNORE` | | Kinds that aren't recorded, such as `cache, redis` |
| `MINI_SCOPE_IGNORE_PATHS` | `/_debugbar*, /_monitor*, /up, /build/*, /favicon.ico` | Request paths that aren't recorded, with `*` for anything |
| `MINI_SCOPE_LOG_LEVEL` | `info` | The lowest level of log lines recorded: `error`, `warn`, `info`, `debug` |
| `MINI_SCOPE_STORAGE` | `mini-scope` | The directory under `storage/`, or `memory` |
| `MINI_SCOPE_MCP` | `false` | Whether AI agents get tools to read the records |

Ignoring a kind of work ignores what it does too: with `MINI_SCOPE_IGNORE=command`, the queries of commands aren't recorded either. Mini Scope's own requests and commands never are.

## Storage

Records are lines of JSON in `storage/mini-scope`, one file per hour and process. The web server, the queue worker, and the scheduler each write their own, and the dashboard reads them all, so it shows the whole application whichever process answers. On several servers, each shows its own records unless `storage/` is shared.

Every hour, the application deletes what is older than `MINI_SCOPE_KEEP_HOURS`. One request, job, command, or task leaves at most 2000 records behind, and long values are cut, so a job that loops doesn't fill the disk.

```sh
laravel mini-scope:status   # how many records of each kind, and how many of them failed
laravel mini-scope:prune    # delete what is too old, now
laravel mini-scope:clear    # delete everything
```

```text
$ laravel mini-scope:status
┌───────────┬─────────┬────────┐
│ Kind      ┆ Records ┆ Failed │
╞═══════════╪═════════╪════════╡
│ request   ┆ 2       ┆ 1      │
│ command   ┆ 0       ┆ 0      │
│ job       ┆ 0       ┆ 0      │
│ schedule  ┆ 0       ┆ 0      │
│ exception ┆ 1       ┆ 1      │
│ log       ┆ 3       ┆ 2      │
│ query     ┆ 3       ┆ 0      │
│ http      ┆ 1       ┆ 1      │
│ mail      ┆ 0       ┆ 0      │
│ sms       ┆ 0       ┆ 0      │
│ cache     ┆ 0       ┆ 0      │
│ redis     ┆ 0       ┆ 0      │
└───────────┴─────────┴────────┘

$ laravel mini-scope:prune
Pruned 0 old files.

$ laravel mini-scope:clear
Cleared every record.
```

Recording costs a line written to a file for each thing recorded. On a busy application, leave out what you don't read: `MINI_SCOPE_IGNORE=cache, redis` and `MINI_SCOPE_LOG_LEVEL=warn` take most of it away.

## From your code

`mini_scope::records` returns the records that fit a filter, newest first, 50 unless you set a `limit`:

```rust
use mini_scope::{Filter, Kind};

let failed_jobs = mini_scope::records(Filter::of(Kind::Job).failed()).await?;
let checkouts = mini_scope::records(Filter::of(Kind::Request).search("/checkout").limit(200)).await?;

// The newest checkout and everything it did: its queries, outgoing requests, log lines, and errors.
if let Some(request) = checkouts.first() {
    for record in mini_scope::records(Filter::all().batch(&request.id)).await? {
        println!("{} {} {} ms", record.kind.name(), record.title, record.duration_ms.unwrap_or_default());
    }
}
```

For the checkout above, newest first, this prints:

```text
log the payment gateway failed 0 ms
exception the payment gateway failed 0 ms
log payment failed 0 ms
http POST https://api.stripe.com/v1/payment_intents 1802.31 ms
query select * from `carts` where `id` = ? 2.04 ms
request POST /checkout 1840.52 ms
```

Log lines and errors take no time, so their `duration_ms` is `None`.

| Filter | Keeps |
| --- | --- |
| `Filter::all()`, `Filter::of(Kind::Query)` | Every kind, or one |
| `.failed()` | [What failed](#what-counts-as-failed): a `5xx` answer, a failed job, a query error, an `error` log line |
| `.work()` | Requests, commands, jobs, and scheduled tasks, without what they did |
| `.search("orders")` | Records with the text in their title or fields, whatever its case |
| `.batch(id)` | One request, job, command, or task, and what it did |
| `.before(id)` | Records older than this one, for the next page |
| `.limit(200)` | At most this many, at least 1, and never more than 2000 |

A `Record` has its `kind`, `id`, `batch`, `at` (milliseconds since 1970), `duration_ms`, `failed`, a `title` (`GET /orders/7`, the SQL, the log message), and `fields` with the rest, such as a request's `status` and `route`. As JSON, which is what the dashboard and the agent tools get:

```json
{
  "kind": "request",
  "id": "000661bfd66ed64b00034a48",
  "batch": "000661bfd66ed64b00034a48",
  "at": 1796326424499,
  "duration_ms": 1840.52,
  "failed": true,
  "title": "POST /checkout",
  "fields": {
    "status": 500,
    "method": "POST",
    "path": "/checkout",
    "url.scheme": "http",
    "route": "/checkout",
    "request_id": "7e7ddedc98c905b15f2038b5d2cc5680"
  }
}
```

## AI agents

The package ships an [agent skill](skills/mini-scope/SKILL.md), and tools for [MCP for Laravel Rust](https://crates.io/crates/mcp-for-laravel-rust):

```sh
cargo add mcp-for-laravel-rust
laravel mcp:install
```

```ini
MINI_SCOPE_MCP=true
```

| Tool | |
| --- | --- |
| `mini_scope_records` | Lists records, by kind, text, and failure |
| `mini_scope_record` | Reads one record with everything that happened in its batch, oldest first |

The tools are off until you set `MINI_SCOPE_MCP=true`: log lines can hold what your users entered, and that is nothing an agent should reach by accident. They only read.

A caller with a token of its own (`MCP_TOKENS`) needs the ability `mini-scope.read` for both tools. The owner of `MCP_TOKEN` and `mcp:serve` at the terminal may call them without it.

```
> Why did the newsletter job fail last night?
```

The agent calls `mini_scope_records` with `kind: "job"`, `search: "newsletter"`, and `failed: true`, then `mini_scope_record` with the `id` it found, and reads the `exception` record in the job's batch: the message, its causes (`chain`), and the line (`location`). A job's title is its name, such as `app::jobs::SendNewsletter`, and the search ignores case.

## Testing

In tests, records are kept in memory, and recorded once the test starts logging, which Laravel allows once in a test binary:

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

A job run with `app.job(..)` is recorded, but a test attempt that fails is not flagged as `failed`. Dispatch the job to test that.

## License

MIT. See [LICENSE.md](LICENSE.md).
