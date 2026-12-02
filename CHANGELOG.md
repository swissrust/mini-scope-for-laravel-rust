# Changelog

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 0.1.0

- Records requests, console commands, queued jobs, and scheduled tasks, and what each did: queries, cache and Redis calls, outgoing HTTP requests, emails, SMS, log lines, and reported errors.
- A dashboard at `/_mini-scope` that lists, filters, and searches them, and shows each with everything that happened in it.
- The dashboard is open locally only. Elsewhere it needs `MINI_SCOPE_TOKEN`, and can be limited to addresses with `MINI_SCOPE_ALLOW`.
- Records are kept in files that every process of the application reads, for `MINI_SCOPE_KEEP_HOURS`.
- `mini_scope::records` to read them from code, and the commands `mini-scope:status`, `mini-scope:prune`, and `mini-scope:clear`.
- Tools for AI agents through `mcp-for-laravel-rust`, with `MINI_SCOPE_MCP=true`: `mini_scope_records` and `mini_scope_record`. An agent skill in `skills/mini-scope`.
