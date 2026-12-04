# Changelog

## 2.0.0

- Needs Laravel for Rust 0.2 and MCP for Laravel Rust 2. An application on Laravel for Rust 0.1 stays on version 1 of this package. Nothing else changes: no code or configuration of an application needs to be touched for this package.

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 1.1.0

- The tools for agents need an ability from callers with a token of their own: `mini-scope.read` for `mini_scope_records`, `mini_scope_record`. Nothing changes for `MCP_TOKEN` and for `mcp:serve`.
- Needs MCP for Laravel Rust 1.2.

## 1.0.1

Security fixes from an audit of the package, and the first version numbered as stable.

- A request's path was recorded whole, and with it the token of the framework's own password reset link, which agents with read-only tools could then read. A part of the path whose route parameter is named like a secret (`{token}`, `{signature}`, `{code}`, and the like) is recorded as `********`.
- The check that keeps other sites' pages out of the token-less local mode reads the request's own `Host` header. Behind a proxy the application trusts, the framework takes `X-Forwarded-Host` for the host, which a page in the browser could write. A forwarded host has to be one of the application's own names too.
- `MiniScopeConfig` no longer shows the token in its debug form.

## 0.1.0

- Records requests, console commands, queued jobs, and scheduled tasks, and what each did: queries, cache and Redis calls, outgoing HTTP requests, emails, SMS, log lines, and reported errors.
- A dashboard at `/_mini-scope` that lists, filters, and searches them, and shows each with everything that happened in it.
- The dashboard is open locally only. Elsewhere it needs `MINI_SCOPE_TOKEN`, and can be limited to addresses with `MINI_SCOPE_ALLOW`.
- Records are kept in files that every process of the application reads, for `MINI_SCOPE_KEEP_HOURS`.
- `mini_scope::records` to read them from code, and the commands `mini-scope:status`, `mini-scope:prune`, and `mini-scope:clear`.
- Tools for AI agents through `mcp-for-laravel-rust`, with `MINI_SCOPE_MCP=true`: `mini_scope_records` and `mini_scope_record`. An agent skill in `skills/mini-scope`.
