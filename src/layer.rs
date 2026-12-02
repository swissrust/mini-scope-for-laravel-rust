use std::fmt::Debug;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record as Values};
use tracing::{Event, Level, Metadata};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::{LookupSpan, Registry};

use crate::record::{Kind, Record};
use crate::store::Store;

/// The most records one request, job, command, or scheduled task leaves behind, so one that
/// loops doesn't fill the disk.
const MOST_IN_A_BATCH: u32 = 2000;

/// What is recorded and what isn't.
#[derive(Clone)]
pub(crate) struct Recorder {
    pub(crate) store: Store,
    pub(crate) ignored: Vec<Kind>,
    pub(crate) ignored_paths: Vec<String>,
    pub(crate) log_level: Level,
}

impl Recorder {
    fn records(&self, kind: Kind) -> bool {
        !self.ignored.contains(&kind)
    }

    fn ignores_path(&self, path: &str) -> bool {
        path.starts_with(crate::dashboard::PATH)
            || self
                .ignored_paths
                .iter()
                .any(|pattern| matches(pattern, path))
    }

    /// Records an error that was reported, in the batch of the work it happened in.
    pub(crate) fn record_error(&self, error: &laravel::Error) {
        if !self.records(Kind::Exception) {
            return;
        }
        let batch = batch_of_current_span();
        if batch
            .as_ref()
            .is_some_and(|batch| batch.is_full_or_ignored(self))
        {
            return;
        }

        let (id, at) = self.store.next_id();
        let mut fields = Map::new();
        fields.insert("status".to_owned(), error.status().as_u16().into());
        fields.insert(
            "chain".to_owned(),
            error
                .chain()
                .map(|cause| Value::String(cause.to_string()))
                .collect(),
        );
        if let Some(location) = error.location() {
            fields.insert("location".to_owned(), location.to_string().into());
        }

        self.store.write(Record {
            kind: Kind::Exception,
            id,
            batch: batch.map(|batch| batch.id.clone()),
            at,
            duration_ms: None,
            failed: true,
            title: error.to_string(),
            fields,
        });
    }
}

/// A `tracing` layer that turns the spans and events Laravel emits into records.
pub(crate) struct Collect {
    pub(crate) recorder: Recorder,
}

/// The request, job, command, or scheduled task that spans and events belong to.
struct Batch {
    id: String,
    /// What started it. `None` for a tick.
    kind: Option<Kind>,
    path: Option<String>,
    command: Option<String>,
    records: AtomicU32,
}

impl Batch {
    /// Whether the work isn't recorded, so what happens inside of it isn't either.
    fn is_ignored(&self, recorder: &Recorder) -> bool {
        match self.kind {
            // Ticks run every few seconds, forever. Recording them would bury everything else.
            None => true,
            Some(kind) => {
                !recorder.records(kind)
                    || self
                        .path
                        .as_deref()
                        .is_some_and(|path| recorder.ignores_path(path))
                    || self
                        .command
                        .as_deref()
                        .is_some_and(|command| command.starts_with("mini-scope:"))
            }
        }
    }

    fn is_full_or_ignored(&self, recorder: &Recorder) -> bool {
        self.is_ignored(recorder) || self.records.fetch_add(1, Ordering::Relaxed) >= MOST_IN_A_BATCH
    }
}

/// What the layer keeps on a span while it is open.
struct Tracked {
    batch: Option<Arc<Batch>>,
    /// Set on spans that become a record.
    kind: Option<Kind>,
    starts_the_batch: bool,
    id: String,
    at: u64,
    opened: Instant,
    fields: Map<String, Value>,
}

impl Layer<Registry> for Collect {
    fn max_level_hint(&self) -> Option<LevelFilter> {
        // Laravel opens the spans of queries and cache calls at this level.
        Some(LevelFilter::DEBUG)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, Registry>) {
        let Some(span) = context.span(id) else {
            return;
        };
        let metadata = span.metadata();
        if metadata.target() == "laravel::untraced" || *metadata.level() > Level::DEBUG {
            return;
        }

        let inherited = span
            .scope()
            .skip(1)
            .find_map(|ancestor| ancestor.extensions().get::<Tracked>()?.batch.clone());
        let kind = kind_of(metadata);
        let is_a_tick = metadata.target() == "laravel::tick";
        if inherited.is_none() && kind.is_none() && !is_a_tick {
            return;
        }

        let mut fields = Fields::default();
        if kind.is_some() {
            attributes.record(&mut fields);
        }

        let (record_id, at) = self.recorder.store.next_id();
        let starts_the_batch =
            inherited.is_none() && (is_a_tick || kind.is_some_and(Kind::starts_a_batch));
        let batch = match inherited {
            Some(batch) => Some(batch),
            None if starts_the_batch => {
                let text = |field: &str| {
                    fields
                        .rest
                        .get(field)
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                };

                Some(Arc::new(Batch {
                    id: record_id.clone(),
                    kind,
                    path: text("path"),
                    command: text("command"),
                    records: AtomicU32::new(0),
                }))
            }
            None => None,
        };

        span.extensions_mut().insert(Tracked {
            batch,
            kind,
            starts_the_batch,
            id: record_id,
            at,
            opened: Instant::now(),
            fields: fields.rest,
        });
    }

    fn on_record(&self, id: &Id, values: &Values<'_>, context: Context<'_, Registry>) {
        let Some(span) = context.span(id) else {
            return;
        };

        if let Some(tracked) = span.extensions_mut().get_mut::<Tracked>()
            && tracked.kind.is_some()
        {
            let mut fields = Fields {
                rest: std::mem::take(&mut tracked.fields),
                ..Fields::default()
            };
            values.record(&mut fields);
            tracked.fields = fields.rest;
        }
    }

    fn on_close(&self, id: Id, context: Context<'_, Registry>) {
        let Some(span) = context.span(&id) else {
            return;
        };
        let Some(tracked) = span.extensions_mut().remove::<Tracked>() else {
            return;
        };
        let Some(kind) = tracked.kind else {
            return;
        };
        let recorder = &self.recorder;
        if !recorder.records(kind) {
            return;
        }
        if let Some(batch) = &tracked.batch {
            let dropped = if tracked.starts_the_batch {
                batch.is_ignored(recorder)
            } else {
                batch.is_full_or_ignored(recorder)
            };
            if dropped {
                return;
            }
        }

        let mut fields = tracked.fields;
        let status = fields
            .get("http.response.status_code")
            .or_else(|| fields.get("status"))
            .and_then(Value::as_u64);
        let failed = fields
            .remove("otel.status_code")
            .is_some_and(|status| status == "error")
            || (kind == Kind::Request && status.is_some_and(|status| status >= 500));
        if kind == Kind::Request {
            hide_path_secrets(&mut fields);
        }
        let title = title_of(kind, &fields, span.metadata().name());
        tidy(&mut fields);
        // Laravel's own ID of the request or job, which its log lines carry too.
        if let Some(id) = fields.remove("id") {
            fields.insert(format!("{}_id", kind.name()), id);
        }

        recorder.store.write(Record {
            kind,
            id: tracked.id,
            batch: tracked.batch.as_ref().map(|batch| batch.id.clone()),
            at: tracked.at,
            duration_ms: Some((tracked.opened.elapsed().as_secs_f64() * 100_000.0).round() / 100.0),
            failed,
            title,
            fields,
        });
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, Registry>) {
        let metadata = event.metadata();
        // The request's own record already says what Laravel's access log line says.
        if *metadata.level() > Level::DEBUG
            || metadata.target().starts_with("sqlx")
            || metadata.target() == "laravel::request"
        {
            return;
        }

        let batch = context.event_span(event).and_then(|span| {
            span.scope()
                .find_map(|span| span.extensions().get::<Tracked>()?.batch.clone())
        });
        let recorder = &self.recorder;
        if *metadata.level() > recorder.log_level
            || !recorder.records(Kind::Log)
            || batch
                .as_ref()
                .is_some_and(|batch| batch.is_full_or_ignored(recorder))
        {
            return;
        }

        let mut fields = Fields::default();
        event.record(&mut fields);
        fields.rest.insert(
            "level".to_owned(),
            metadata.level().as_str().to_lowercase().into(),
        );
        fields
            .rest
            .insert("target".to_owned(), metadata.target().into());

        let (id, at) = recorder.store.next_id();
        recorder.store.write(Record {
            kind: Kind::Log,
            id,
            batch: batch.as_ref().map(|batch| batch.id.clone()),
            at,
            duration_ms: None,
            failed: *metadata.level() == Level::ERROR,
            title: fields.message,
            fields: fields.rest,
        });
    }
}

/// The batch of the work the current span belongs to.
fn batch_of_current_span() -> Option<Arc<Batch>> {
    tracing::Span::current()
        .with_subscriber(|(id, dispatch)| {
            let span = dispatch.downcast_ref::<Registry>()?.span(id)?;

            span.scope()
                .find_map(|span| span.extensions().get::<Tracked>()?.batch.clone())
        })
        .flatten()
}

fn kind_of(metadata: &Metadata<'_>) -> Option<Kind> {
    Some(match (metadata.target(), metadata.name()) {
        ("laravel::request", "request") => Kind::Request,
        ("laravel::console", "command") => Kind::Command,
        ("laravel::queue", "job") => Kind::Job,
        ("laravel::schedule", "scheduled_task") => Kind::Schedule,
        ("laravel::db", "db_query") => Kind::Query,
        ("laravel::cache", _) => Kind::Cache,
        ("laravel::redis", _) => Kind::Redis,
        ("laravel::http::client", "http_client") => Kind::Http,
        ("laravel::mail", _) => Kind::Mail,
        ("laravel::sms", _) => Kind::Sms,
        _ => return None,
    })
}

fn title_of(kind: Kind, fields: &Map<String, Value>, name: &str) -> String {
    let text = |field: &str| {
        fields
            .get(field)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let operation = match text("otel.name") {
        "" => name,
        operation => operation,
    };

    match kind {
        Kind::Request => format!("{} {}", text("method"), text("path")),
        Kind::Command => text("command").to_owned(),
        Kind::Job => text("job").to_owned(),
        Kind::Schedule => text("task").to_owned(),
        Kind::Query => match text("db.query.text") {
            "" => operation.to_owned(),
            sql => sql.to_owned(),
        },
        Kind::Cache => format!("{operation} {}", text("cache.key"))
            .trim_end()
            .to_owned(),
        Kind::Http => format!("{} {}", text("method"), text("url")),
        Kind::Mail => format!("{operation} {}", text("mail.mailable"))
            .trim_end()
            .to_owned(),
        Kind::Redis | Kind::Sms | Kind::Log | Kind::Exception => operation.to_owned(),
    }
}

/// What a route parameter's name holds when its value lets someone in, as the `{token}` of the
/// framework's own password reset page does.
const SECRET_PARAMETERS: [&str; 8] = [
    "token",
    "secret",
    "password",
    "key",
    "signature",
    "code",
    "hash",
    "credential",
];

/// Hides the parts of a request's path that its route names as secrets. The records are kept
/// for a day and read by agents; a reset link is good for an hour.
fn hide_path_secrets(fields: &mut Map<String, Value>) {
    let (Some(route), Some(path)) = (
        fields.get("route").and_then(Value::as_str),
        fields.get("path").and_then(Value::as_str),
    ) else {
        return;
    };
    let names: Vec<&str> = route.split('/').collect();
    let parts: Vec<&str> = path.split('/').collect();
    if names.len() != parts.len() {
        return;
    }

    let hidden: Vec<&str> = names
        .iter()
        .zip(&parts)
        .map(|(name, part)| {
            let name = name.to_ascii_lowercase();
            let is_secret = name.starts_with('{')
                && SECRET_PARAMETERS.iter().any(|secret| name.contains(secret));

            if is_secret { "********" } else { part }
        })
        .collect();
    let hidden = hidden.join("/");

    for field in ["path", "url.path"] {
        if fields.contains_key(field) {
            fields.insert(field.to_owned(), hidden.clone().into());
        }
    }
}

/// Takes away the fields that only repeat others in OpenTelemetry's words.
fn tidy(fields: &mut Map<String, Value>) {
    fields.retain(|name, value| {
        !value.is_null()
            && !name.starts_with("otel.")
            && !matches!(
                name.as_str(),
                "http.request.method"
                    | "http.request.method_original"
                    | "http.route"
                    | "url.path"
                    | "url.full"
            )
    });
    if let Some(status) = fields.remove("http.response.status_code") {
        fields.insert("status".to_owned(), status);
    }
}

/// Whether a path matches a pattern in which `*` stands for anything.
fn matches(pattern: &str, path: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(mut rest) = path.strip_prefix(parts.next().unwrap_or_default()) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };

    for part in middle {
        match rest.find(part) {
            Some(found) => rest = &rest[found + part.len()..],
            None => return false,
        }
    }

    rest.ends_with(last)
}

#[derive(Default)]
struct Fields {
    message: String,
    rest: Map<String, Value>,
}

impl Fields {
    fn insert(&mut self, field: &Field, value: Value) {
        self.rest.insert(field.name().to_owned(), value);
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.insert(field, format!("{value:?}").into());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            value.clone_into(&mut self.message);
        } else {
            self.insert(field, value.into());
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, value.into());
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn paths_are_matched_with_stars() {
        assert!(matches("/up", "/up"));
        assert!(!matches("/up", "/upload"));
        assert!(matches("/build/*", "/build/app.js"));
        assert!(matches("*.map", "/build/app.js.map"));
        assert!(!matches("/build/*", "/orders"));
    }

    #[test]
    fn a_secret_in_the_path_is_hidden_by_the_name_of_its_route_parameter() {
        let mut fields = serde_json::json!({
            "route": "/reset-password/{token}",
            "path": "/reset-password/s3cret",
        });
        super::hide_path_secrets(fields.as_object_mut().expect("fields"));
        assert_eq!(fields["path"], "/reset-password/********");

        let mut fields = serde_json::json!({ "route": "/users/{user}", "path": "/users/7" });
        super::hide_path_secrets(fields.as_object_mut().expect("fields"));
        assert_eq!(fields["path"], "/users/7");
    }
}
