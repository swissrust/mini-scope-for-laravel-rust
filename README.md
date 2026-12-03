# Mini Scope for Laravel Rust

[![Tests](https://github.com/swissrust/mini-scope-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/mini-scope-for-laravel-rust/actions/workflows/tests.yml)
[![Crates.io](https://img.shields.io/crates/v/mini-scope-for-laravel-rust.svg)](https://crates.io/crates/mini-scope-for-laravel-rust)
[![Docs](https://docs.rs/mini-scope-for-laravel-rust/badge.svg)](https://docs.rs/mini-scope-for-laravel-rust)
[![License](https://img.shields.io/crates/l/mini-scope-for-laravel-rust.svg)](LICENSE.md)

A searchable history of what your [Laravel for Rust](https://laravel.com/rust) application did.

Mini Scope writes down every request, queued job, console command, and scheduled task, and what each of them did on the way: its queries, cache and Redis calls, outgoing HTTP requests, emails, log lines, and errors. When a customer says "it didn't work at about three", you open the dashboard and look.

![The dashboard: a list of requests and commands, and one request opened with its queries](https://raw.githubusercontent.com/swissrust/mini-scope-for-laravel-rust/main/art/dashboard.png)

It is what [Laravel Telescope](https://laravel.com/docs/telescope) is for PHP, in small: one provider, no database tables, no build step.

## Installation

```sh
cargo add mini-scope-for-laravel-rust
```

Register the provider in `src/app.rs`:

```rust
use laravel::Application;

Application::configure().with_providers(|providers| {
    providers.add(mini_scope::MiniScopeServiceProvider);
});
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

A request, command, job, or scheduled task starts a **batch**. Everything that happens inside of it belongs to the batch, so the dashboard shows a request together with its queries and log lines, and a query together with the request it ran in.

Long-running commands, such as `serve` and `queue:work`, are not recorded themselves; the requests and jobs they run are. Ticks aren't recorded.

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
| Locally: `APP_DEBUG=true` and `APP_ENV=local` | Open |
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
- **failed only** shows `5xx` requests, failed jobs, commands and tasks, failed queries and outgoing requests, errors, and `error` log lines.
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
laravel mini-scope:status   # how many records of each kind
laravel mini-scope:prune    # delete what is too old, now
laravel mini-scope:clear    # delete everything
```

Recording costs a line written to a file for each thing recorded. On a busy application, leave out what you don't read: `MINI_SCOPE_IGNORE=cache, redis` and `MINI_SCOPE_LOG_LEVEL=warn` take most of it away.

## From your code

```rust
use mini_scope::{Filter, Kind};

let failed_jobs = mini_scope::records(Filter::of(Kind::Job).failed()).await?;
let slow = mini_scope::records(Filter::of(Kind::Request).search("/checkout").limit(200)).await?;
let everything_it_did = mini_scope::records(Filter::all().batch(&request.id)).await?;
```

## With the other packages

- [Debugbar](https://crates.io/crates/debugbar-for-laravel-rust) shows the request you are looking at, in depth, while you develop. Mini Scope shows every request, job, and command that ran, afterwards, in production too.
- [Monitor](https://crates.io/crates/monitor-for-laravel-rust) shows how the application is doing in numbers. Mini Scope shows the single request behind a number.

## AI agents

A caller with a token of its own (`MCP_TOKENS`) needs an ability for these tools: `mini-scope.read` for `mini_scope_records`, `mini_scope_record`. The owner of `MCP_TOKEN` and `mcp:serve` at the terminal may call them all.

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
| `mini_scope_record` | Reads one record with everything that happened in its batch |

The tools are off until you set `MINI_SCOPE_MCP=true`: log lines can hold what your users entered, and that is nothing an agent should reach by accident. They only read.

```
> Why did the newsletter job fail last night?
```

## Testing

In tests, records are kept in memory, and recorded once the test starts logging, which Laravel allows once in a test binary:

```rust
#[laravel::test]
async fn the_order_page_runs_two_queries(app: Application) {
    let _logging = app.init_logging().expect("logging starts once in this test binary");

    app.get("/orders/7").await.assert_ok();

    let queries = mini_scope::records(Filter::of(Kind::Query)).await.unwrap();
    assert_eq!(queries.len(), 2);
}
```

## License

MIT. See [LICENSE.md](LICENSE.md).
