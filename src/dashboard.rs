use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::container::Inject;
use laravel::prelude::*;
use serde::Serialize;

use crate::config::MiniScopeConfig;
use crate::record::{Kind, Record};
use crate::store::{Count, Filter, Store};

/// Where the dashboard is.
pub(crate) const PATH: &str = "/_mini-scope";

/// `GET /_mini-scope`: the dashboard. The page holds no records: it asks for them, with the
/// token.
pub async fn show() -> Response {
    Response::new(include_str!("../public/mini-scope.html"))
        .with_header("content-type", "text/html; charset=utf-8")
        .with_header("cache-control", "no-store")
        .with_header("x-frame-options", "DENY")
        .with_header("x-content-type-options", "nosniff")
        .with_header("x-robots-tag", "noindex, nofollow")
        .with_header("referrer-policy", "no-referrer")
        .with_header(
            "content-security-policy",
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; \
             base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        )
}

/// The filters of the list.
#[laravel::query]
pub struct Listing {
    kind: Option<String>,
    q: Option<String>,
    failed: Option<bool>,
    work: Option<bool>,
    before: Option<String>,
    limit: Option<usize>,
}

/// A page of the list.
#[derive(Serialize)]
pub struct Page {
    records: Vec<Record>,
    /// The ID to ask for the next page with, when there may be one.
    next: Option<String>,
}

/// `GET /_mini-scope/api/records`: the records that match, newest first.
pub async fn index(store: Inject<Store>, Query(listing): Query<Listing>) -> Json<Page> {
    let limit = listing.limit.unwrap_or(50).clamp(1, 200);
    let mut filter = Filter::all()
        .limit(limit)
        .search(listing.q.unwrap_or_default());
    filter.kind = listing.kind.as_deref().and_then(Kind::of);
    filter.only_failed = listing.failed.unwrap_or(false);
    filter.only_work = listing.work.unwrap_or(false);
    filter.before = listing.before.filter(|id| !id.is_empty());

    let records = store.list(filter).await;
    let next = (records.len() == limit)
        .then(|| records.last().map(|record| record.id.clone()))
        .flatten();

    Json(Page { records, next })
}

/// One record, and what happened with it.
#[derive(Serialize)]
pub struct Detail {
    record: Record,
    /// The request, job, command, or scheduled task it happened in, and everything else that
    /// happened in it, oldest first.
    batch: Vec<Record>,
}

/// `GET /_mini-scope/api/records/{id}`: one record with its batch.
pub async fn record(
    store: Inject<Store>,
    Params(id): Params<String>,
) -> laravel::Result<Json<Detail>> {
    let Some(record) = store.find(&id).await else {
        laravel::abort!(404);
    };

    let mut batch = match &record.batch {
        Some(batch) => store.list(Filter::all().batch(batch).limit(2000)).await,
        None => Vec::new(),
    };
    batch.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Json(Detail { record, batch }))
}

/// What the dashboard shows around the list.
#[derive(Serialize)]
pub struct Stats {
    app: String,
    keep_hours: u64,
    kinds: Vec<&'static str>,
    counts: BTreeMap<Kind, Count>,
}

/// `GET /_mini-scope/api/stats`: how many records there are of each kind.
pub async fn stats(store: Inject<Store>, config: Section<MiniScopeConfig>) -> Json<Stats> {
    Json(Stats {
        app: laravel::config::config().app.name.clone(),
        keep_hours: config.keep_hours.max(1),
        kinds: Kind::ALL.into_iter().map(Kind::name).collect(),
        counts: store.counts().await,
    })
}
