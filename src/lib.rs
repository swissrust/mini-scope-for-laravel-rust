#![warn(missing_docs)]
//! A searchable history of what a [Laravel for Rust](https://laravel.com/rust) application did.
//!
//! Mini Scope writes down every request, queued job, console command, and scheduled task, and
//! what each of them did on the way: its queries, cache and Redis calls, outgoing HTTP requests,
//! emails, log lines, and errors. A dashboard at `/_mini-scope` lists and searches them.
//!
//! # Getting started
//!
//! Register [`MiniScopeServiceProvider`] in `src/app.rs`:
//!
//! ```no_run
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(mini_scope::MiniScopeServiceProvider);
//! });
//! ```
//!
//! Locally, with `APP_DEBUG` on, the dashboard is open. Anywhere else it needs
//! `MINI_SCOPE_TOKEN`, and answers nobody without it. [`MiniScopeConfig`] lists every setting.
//!
//! # What is recorded
//!
//! Each thing recorded is a [`Record`] of a [`Kind`]. A request, job, command, or scheduled task
//! starts a batch, and everything that happens inside of it carries the batch's ID, which is how
//! the dashboard shows a request together with its queries.
//!
//! Mini Scope reads the spans and events Laravel emits for tracing, so it sees what Laravel
//! chose to put there: SQL without its values, addresses with their query values redacted, and
//! emails without recipients, subjects, or bodies. Log lines are recorded as your code wrote them.
//!
//! # From your code
//!
//! ```no_run
//! # async fn example() -> laravel::Result<()> {
//! use mini_scope::{Filter, Kind};
//!
//! let failed_jobs = mini_scope::records(Filter::of(Kind::Job).failed()).await?;
//! # Ok(())
//! # }
//! ```

mod access;
mod commands;
mod config;
mod dashboard;
mod layer;
mod local;
mod provider;
mod record;
mod store;
mod tools;

pub use config::MiniScopeConfig;
pub use provider::MiniScopeServiceProvider;
pub use record::{Kind, Record};
pub use store::{Filter, Store};

/// The records that match a filter, newest first.
///
/// # Errors
///
/// Fails when the provider isn't registered or Mini Scope is turned off.
pub async fn records(filter: Filter) -> laravel::Result<Vec<Record>> {
    let store = laravel::container::resolve::<Store>().await?;

    Ok(store.list(filter).await)
}
