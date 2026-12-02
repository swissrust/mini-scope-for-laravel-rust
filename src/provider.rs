use std::path::PathBuf;
use std::time::Duration;

use laravel::config::{Config, Env};
use laravel::container::{Inject, Registrar};
use laravel::foundation::ServiceProvider;
use tracing::Level;

use crate::config::{MiniScopeConfig, SHORTEST_TOKEN};
use crate::layer::{Collect, Recorder};
use crate::record::Kind;
use crate::store::Store;
use crate::{access, dashboard};

const PRUNE: &str = "mini-scope:prune";

/// Registers Mini Scope: what records, the dashboard, and the tick that forgets old records.
///
/// It registers nothing when `MINI_SCOPE_ENABLED` is off.
///
/// ```no_run
/// use laravel::Application;
///
/// Application::configure().with_providers(|providers| {
///     providers.add(mini_scope::MiniScopeServiceProvider);
/// });
/// ```
pub struct MiniScopeServiceProvider;

impl ServiceProvider for MiniScopeServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<MiniScopeConfig>().clone();
        if !config.enabled {
            return;
        }

        app.discover(env!("CARGO_CRATE_NAME"));
        mcp::skill("mini-scope", include_str!("../skills/mini-scope/SKILL.md"));
        if config.mcp {
            crate::tools::register();
        }

        let token = config.token.as_deref().unwrap_or_default().trim().len();
        if (1..SHORTEST_TOKEN).contains(&token) {
            tracing::warn!(
                target: "mini_scope",
                "MINI_SCOPE_TOKEN is shorter than {SHORTEST_TOKEN} characters, which can be guessed. It opens nothing."
            );
        }

        let store = Store::new(directory_of(app.config(), &config), config.keep_hours);
        let recorder = Recorder {
            store: store.clone(),
            ignored: listed(config.ignore.as_deref().unwrap_or_default())
                .filter_map(|kind| Kind::of(&kind))
                .collect(),
            ignored_paths: listed(&config.ignore_paths).collect(),
            log_level: level_of(&config.log_level),
        };

        app.instance(store);
        app.logging().layer(Collect {
            recorder: recorder.clone(),
        });
        app.errors()
            .report_all(move |error| recorder.record_error(error));

        app.ticks()
            .every(Duration::from_secs(3600), prune)
            .name(PRUNE);

        app.routing().web(|route| {
            route.middleware(access::reach).group(|route| {
                route.get(dashboard::PATH, dashboard::show);
            });
            route.middleware(access::authorize).group(|route| {
                route.get("/_mini-scope/api/stats", dashboard::stats);
                route.get("/_mini-scope/api/records", dashboard::index);
                route.get("/_mini-scope/api/records/{id}", dashboard::record);
            });
        });
    }
}

async fn prune(store: Inject<Store>) -> laravel::Result<()> {
    store.prune().await;

    Ok(())
}

fn listed(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(ToOwned::to_owned)
}

fn level_of(name: &str) -> Level {
    match name.trim().to_ascii_lowercase().as_str() {
        "error" => Level::ERROR,
        "warn" | "warning" => Level::WARN,
        "debug" => Level::DEBUG,
        _ => Level::INFO,
    }
}

/// Where records are kept. Tests keep them in memory unless they name a directory.
fn directory_of(config: &Config, mini_scope: &MiniScopeConfig) -> Option<PathBuf> {
    match mini_scope.storage.as_deref().map(str::trim) {
        Some("memory") => None,
        Some(directory) if !directory.is_empty() => Some(config.app.storage_path(directory)),
        _ if config.app.env.as_str() == "testing" => None,
        _ => Some(config.app.storage_path("mini-scope")),
    }
}
