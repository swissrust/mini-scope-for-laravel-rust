use laravel::config::Section;

/// The shortest `MINI_SCOPE_TOKEN` the dashboard accepts. Anything shorter can be guessed.
pub(crate) const SHORTEST_TOKEN: usize = 32;

/// The package's configuration, read from the `MINI_SCOPE_*` environment variables.
#[derive(Clone, Section)]
pub struct MiniScopeConfig {
    /// Whether anything is recorded. Off, the provider registers nothing.
    #[env("MINI_SCOPE_ENABLED", default = true)]
    pub enabled: bool,
    /// The token the dashboard asks for: at least 32 random characters. Without one, the
    /// dashboard is only there locally, while `APP_DEBUG` is on.
    #[env("MINI_SCOPE_TOKEN")]
    pub token: Option<String>,
    /// The addresses and networks that may open the dashboard, separated by commas, such as
    /// `203.0.113.7, 10.0.0.0/8`. Unset, the token alone decides.
    #[env("MINI_SCOPE_ALLOW")]
    pub allow: Option<String>,
    /// How many hours records are kept.
    #[env("MINI_SCOPE_KEEP_HOURS", default = 24)]
    pub keep_hours: u64,
    /// The kinds that aren't recorded, separated by commas, such as `cache, redis`.
    #[env("MINI_SCOPE_IGNORE")]
    pub ignore: Option<String>,
    /// The request paths that aren't recorded, separated by commas, with `*` for anything.
    /// Mini Scope's own requests never are.
    #[env("MINI_SCOPE_IGNORE_PATHS", default = "/_debugbar*, /_monitor*, /up, /build/*, /favicon.ico".to_owned())]
    pub ignore_paths: String,
    /// The lowest level of log lines that are recorded: `error`, `warn`, `info`, or `debug`.
    #[env("MINI_SCOPE_LOG_LEVEL", default = "info".to_owned())]
    pub log_level: String,
    /// The directory under `storage/` the records are kept in, or `memory` to keep the latest
    /// in the process only.
    #[env("MINI_SCOPE_STORAGE")]
    pub storage: Option<String>,
    /// Whether AI agents get tools to read the records, through the application's MCP server.
    /// Off unless you turn it on: log lines can hold what your users entered.
    #[env("MINI_SCOPE_MCP", default = false)]
    pub mcp: bool,
}

/// The configuration holds secrets, so its debug form names none of its values.
impl std::fmt::Debug for MiniScopeConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MiniScopeConfig")
            .finish_non_exhaustive()
    }
}
