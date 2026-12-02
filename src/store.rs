use std::collections::{BTreeMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

use crate::record::{Kind, Record};

const MICROS_AN_HOUR: u64 = 3_600_000_000;
const MOST_IN_MEMORY: usize = 5000;
const MOST_AT_ONCE: usize = 2000;

/// Counts the IDs of the process, so no two are the same within a microsecond.
static SEQUENCE: AtomicU32 = AtomicU32::new(0);

/// Which records to read.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub(crate) kind: Option<Kind>,
    pub(crate) search: Option<String>,
    pub(crate) only_failed: bool,
    pub(crate) only_work: bool,
    pub(crate) batch: Option<String>,
    pub(crate) before: Option<String>,
    pub(crate) limit: Option<usize>,
}

impl Filter {
    /// Records of every kind.
    pub fn all() -> Self {
        Self::default()
    }

    /// Records of one kind.
    pub fn of(kind: Kind) -> Self {
        Self {
            kind: Some(kind),
            ..Self::default()
        }
    }

    /// Only records that failed.
    #[must_use]
    pub fn failed(mut self) -> Self {
        self.only_failed = true;
        self
    }

    /// Only what starts a batch: requests, commands, jobs, and scheduled tasks, without what
    /// they did.
    #[must_use]
    pub fn work(mut self) -> Self {
        self.only_work = true;
        self
    }

    /// Only records that contain a text, in their title or fields, whatever its case.
    #[must_use]
    pub fn search(mut self, text: impl Into<String>) -> Self {
        self.search = Some(text.into().to_lowercase()).filter(|text| !text.trim().is_empty());
        self
    }

    /// Only records of one batch: a request, job, command, or scheduled task, and what it did.
    #[must_use]
    pub fn batch(mut self, id: impl Into<String>) -> Self {
        self.batch = Some(id.into());
        self
    }

    /// Only records older than the one with an ID, for the next page.
    #[must_use]
    pub fn before(mut self, id: impl Into<String>) -> Self {
        self.before = Some(id.into());
        self
    }

    /// At most this many records. 50 unless said otherwise, and never more than 2000.
    #[must_use]
    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    fn most(&self) -> usize {
        self.limit.unwrap_or(50).clamp(1, MOST_AT_ONCE)
    }

    fn lets_through(&self, record: &Record) -> bool {
        self.kind.is_none_or(|kind| kind == record.kind)
            && (!self.only_failed || record.failed)
            && (!self.only_work || record.kind.starts_a_batch())
            && self
                .batch
                .as_ref()
                .is_none_or(|batch| record.batch.as_ref() == Some(batch))
            && self
                .before
                .as_ref()
                .is_none_or(|before| record.id < *before)
    }

    /// Whether a record's line of JSON can match, told without parsing it.
    fn may_let_through(&self, line: &str) -> bool {
        self.kind
            .is_none_or(|kind| kind_of_line(line) == Some(kind.name()))
            && (!self.only_failed || line.contains("\"failed\":true"))
            && (!self.only_work
                || kind_of_line(line)
                    .and_then(Kind::of)
                    .is_some_and(Kind::starts_a_batch))
            && self
                .batch
                .as_ref()
                .is_none_or(|batch| line.contains(batch.as_str()))
            && self
                .search
                .as_ref()
                .is_none_or(|text| line.to_lowercase().contains(text.as_str()))
    }
}

/// How many records there are of a kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Count {
    /// All of them.
    pub total: u64,
    /// Those that failed.
    pub failed: u64,
}

/// Where the records are kept: files under `storage/`, one per hour and process, which every
/// process of the application reads, or the process's memory.
#[derive(Clone)]
pub struct Store(Arc<Inner>);

struct Inner {
    place: Place,
    keep_hours: u64,
}

enum Place {
    Memory(Mutex<VecDeque<Record>>),
    Disk {
        directory: PathBuf,
        open: Mutex<Option<(u64, File)>>,
    },
}

impl Store {
    pub(crate) fn new(directory: Option<PathBuf>, keep_hours: u64) -> Self {
        let place = match directory {
            Some(directory) => Place::Disk {
                directory,
                open: Mutex::default(),
            },
            None => Place::Memory(Mutex::default()),
        };

        Self(Arc::new(Inner {
            place,
            keep_hours: keep_hours.max(1),
        }))
    }

    /// An ID for something that starts now, and the time it starts at. IDs sort by time, and two
    /// processes never make the same.
    pub(crate) fn next_id(&self) -> (String, u64) {
        let micros = micros_now();
        let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed) & 0xffff;

        (
            format!(
                "{micros:016x}{sequence:04x}{:04x}",
                std::process::id() & 0xffff
            ),
            micros / 1000,
        )
    }

    /// Keeps a record. A record that can't be written is lost, and the application goes on.
    pub(crate) fn write(&self, record: Record) {
        let record = record.within_limits();

        match &self.0.place {
            Place::Memory(records) => {
                let mut records = records.lock().unwrap_or_else(PoisonError::into_inner);
                if records.len() >= MOST_IN_MEMORY {
                    records.pop_front();
                }
                records.push_back(record);
            }
            Place::Disk { directory, open } => {
                let Ok(mut line) = serde_json::to_string(&record) else {
                    return;
                };
                line.push('\n');

                let hour = micros_now() / MICROS_AN_HOUR;
                let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
                if open.as_ref().is_none_or(|(of_hour, _)| *of_hour != hour) {
                    *open = file_of(directory, hour).map(|file| (hour, file));
                }
                if let Some((_, file)) = open.as_mut() {
                    let _ = file.write_all(line.as_bytes());
                }
            }
        }
    }

    /// The records that match a filter, newest first.
    pub async fn list(&self, filter: Filter) -> Vec<Record> {
        self.off_the_runtime(move |store| store.read(&filter))
            .await
            .unwrap_or_default()
    }

    /// The record with an ID.
    pub async fn find(&self, id: &str) -> Option<Record> {
        let id = id.to_owned();

        self.off_the_runtime(move |store| {
            let filter = Filter {
                search: Some(id.clone()),
                limit: Some(MOST_AT_ONCE),
                ..Filter::default()
            };

            store
                .read(&filter)
                .into_iter()
                .find(|record| record.id == id)
        })
        .await
        .flatten()
    }

    /// How many records there are of each kind.
    pub async fn counts(&self) -> BTreeMap<Kind, Count> {
        self.off_the_runtime(|store| store.count())
            .await
            .unwrap_or_default()
    }

    /// Deletes what is older than `MINI_SCOPE_KEEP_HOURS`. Returns how many files went.
    pub async fn prune(&self) -> usize {
        self.off_the_runtime(|store| store.forget(Some(store.0.keep_hours)))
            .await
            .unwrap_or_default()
    }

    /// Deletes every record.
    pub async fn clear(&self) -> usize {
        self.off_the_runtime(|store| store.forget(None))
            .await
            .unwrap_or_default()
    }

    async fn off_the_runtime<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Self) -> T + Send + 'static,
    ) -> Option<T> {
        let store = self.clone();

        tokio::task::spawn_blocking(move || work(&store)).await.ok()
    }

    fn read(&self, filter: &Filter) -> Vec<Record> {
        let most = filter.most();

        let directory = match &self.0.place {
            Place::Memory(records) => {
                let records = records.lock().unwrap_or_else(PoisonError::into_inner);
                let mut found: Vec<Record> = records
                    .iter()
                    .filter(|record| filter.lets_through(record))
                    .filter(|record| {
                        filter.search.is_none()
                            || serde_json::to_string(record)
                                .is_ok_and(|line| filter.may_let_through(&line))
                    })
                    .cloned()
                    .collect();
                found.sort_by(|a, b| b.id.cmp(&a.id));
                found.truncate(most);
                return found;
            }
            Place::Disk { directory, .. } => directory,
        };

        let newest_wanted = filter
            .before
            .as_deref()
            .and_then(hour_of_id)
            .unwrap_or(u64::MAX);
        let mut found = Vec::new();

        for (hour, files) in hours_of(directory).into_iter().rev() {
            if hour > newest_wanted {
                continue;
            }

            let mut of_hour: Vec<Record> = files
                .iter()
                .flat_map(|file| lines_of(file))
                .filter(|line| filter.may_let_through(line))
                .filter_map(|line| serde_json::from_str::<Record>(&line).ok())
                .filter(|record| filter.lets_through(record))
                .collect();
            of_hour.sort_by(|a, b| b.id.cmp(&a.id));
            found.extend(of_hour);

            if found.len() >= most {
                break;
            }
        }

        found.truncate(most);
        found
    }

    fn count(&self) -> BTreeMap<Kind, Count> {
        let mut counts: BTreeMap<Kind, Count> = BTreeMap::new();
        let mut add = |kind: Kind, failed: bool| {
            let count = counts.entry(kind).or_default();
            count.total += 1;
            count.failed += u64::from(failed);
        };

        match &self.0.place {
            Place::Memory(records) => {
                for record in records
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .iter()
                {
                    add(record.kind, record.failed);
                }
            }
            Place::Disk { directory, .. } => {
                for line in hours_of(directory)
                    .values()
                    .flatten()
                    .flat_map(|file| lines_of(file))
                {
                    if let Some(kind) = kind_of_line(&line).and_then(Kind::of) {
                        add(kind, line.contains("\"failed\":true"));
                    }
                }
            }
        }

        counts
    }

    /// Forgets what is older than a number of hours, or everything.
    fn forget(&self, older_than_hours: Option<u64>) -> usize {
        match &self.0.place {
            Place::Memory(records) => {
                let mut records = records.lock().unwrap_or_else(PoisonError::into_inner);
                let before = records.len();
                match older_than_hours {
                    Some(hours) => {
                        let oldest_kept = (micros_now() / 1000).saturating_sub(hours * 3_600_000);
                        records.retain(|record| record.at >= oldest_kept);
                    }
                    None => records.clear(),
                }
                before - records.len()
            }
            Place::Disk { directory, open } => {
                let oldest_kept = older_than_hours
                    .map(|hours| (micros_now() / MICROS_AN_HOUR).saturating_sub(hours));
                if oldest_kept.is_none() {
                    *open.lock().unwrap_or_else(PoisonError::into_inner) = None;
                }

                hours_of(directory)
                    .into_iter()
                    .filter(|(hour, _)| oldest_kept.is_none_or(|oldest_kept| *hour < oldest_kept))
                    .flat_map(|(_, files)| files)
                    .filter(|file| fs::remove_file(file).is_ok())
                    .count()
            }
        }
    }
}

fn micros_now() -> u64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();

    u64::try_from(since_epoch.as_micros()).unwrap_or(u64::MAX)
}

fn hour_of_id(id: &str) -> Option<u64> {
    Some(u64::from_str_radix(id.get(..16)?, 16).ok()? / MICROS_AN_HOUR)
}

/// The kind a line of JSON starts with: records are written with their kind first.
fn kind_of_line(line: &str) -> Option<&str> {
    line.strip_prefix("{\"kind\":\"")?.split('"').next()
}

/// Opens the file of an hour for this process. Only the application's user can read it: records
/// hold what the application did for its users.
fn file_of(directory: &Path, hour: u64) -> Option<File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)
            .ok()?;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    fs::create_dir_all(directory).ok()?;

    options
        .open(directory.join(format!("{hour:08}.{}.jsonl", std::process::id())))
        .ok()
}

/// The files of every process, by the hour they are of.
fn hours_of(directory: &Path) -> BTreeMap<u64, Vec<PathBuf>> {
    let mut hours: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();

    for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| name.ends_with(".jsonl")) else {
            continue;
        };
        if let Some(hour) = name.split('.').next().and_then(|hour| hour.parse().ok()) {
            hours.entry(hour).or_default().push(entry.path());
        }
    }

    hours
}

fn lines_of(file: &Path) -> impl Iterator<Item = String> + use<> {
    File::open(file)
        .ok()
        .into_iter()
        .flat_map(|file| BufReader::new(file).lines().map_while(Result::ok))
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::*;

    fn record(store: &Store, kind: Kind, title: &str, failed: bool, batch: Option<&str>) -> Record {
        let (id, at) = store.next_id();
        let mut fields = Map::new();
        fields.insert("note".to_owned(), json!("Für Zürich"));
        let record = Record {
            kind,
            id,
            batch: batch.map(ToOwned::to_owned),
            at,
            duration_ms: Some(1.5),
            failed,
            title: title.to_owned(),
            fields,
        };
        store.write(record.clone());
        record
    }

    fn on_disk(name: &str) -> Store {
        let directory = std::env::temp_dir()
            .join("mini-scope-tests")
            .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);

        Store::new(Some(directory), 24)
    }

    async fn behaves(store: Store) {
        let request = record(&store, Kind::Request, "GET /orders", false, None);
        let query = record(
            &store,
            Kind::Query,
            "select * from orders",
            false,
            Some(&request.id),
        );
        let failed = record(&store, Kind::Job, "orders.ship", true, None);

        let all = store.list(Filter::all()).await;
        assert_eq!(
            all.iter().map(|record| &record.id).collect::<Vec<_>>(),
            [&failed.id, &query.id, &request.id]
        );

        assert_eq!(
            store.list(Filter::of(Kind::Query)).await,
            vec![query.clone()]
        );
        assert_eq!(
            store.list(Filter::all().failed()).await,
            vec![failed.clone()]
        );
        assert_eq!(
            store.list(Filter::all().work()).await,
            [failed.clone(), request.clone()]
        );
        assert_eq!(
            store.list(Filter::all().batch(&request.id)).await,
            vec![query.clone()]
        );
        assert_eq!(
            store.list(Filter::all().search("FROM ORDERS")).await,
            vec![query.clone()]
        );
        assert_eq!(store.list(Filter::all().search("zürich")).await.len(), 3);
        assert_eq!(
            store.list(Filter::all().before(&query.id)).await,
            vec![request.clone()]
        );
        assert_eq!(
            store.list(Filter::all().limit(1)).await,
            vec![failed.clone()]
        );
        assert_eq!(store.find(&query.id).await, Some(query));
        assert_eq!(store.find("nothing").await, None);

        let counts = store.counts().await;
        assert_eq!(
            counts[&Kind::Job],
            Count {
                total: 1,
                failed: 1
            }
        );
        assert_eq!(
            counts[&Kind::Request],
            Count {
                total: 1,
                failed: 0
            }
        );

        assert_eq!(store.prune().await, 0);
        assert!(store.clear().await > 0);
        assert!(store.list(Filter::all()).await.is_empty());
    }

    #[tokio::test]
    async fn records_are_kept_in_memory() {
        behaves(Store::new(None, 24)).await;
    }

    #[tokio::test]
    async fn records_are_kept_on_disk() {
        behaves(on_disk("store")).await;
    }

    #[tokio::test]
    async fn old_hours_are_pruned() {
        let store = on_disk("prune");
        record(&store, Kind::Log, "now", false, None);
        let Place::Disk { directory, .. } = &store.0.place else {
            unreachable!()
        };
        let old = micros_now() / MICROS_AN_HOUR - 30;
        fs::write(directory.join(format!("{old:08}.1.jsonl")), "{}\n").expect("a file");

        assert_eq!(store.prune().await, 1);
        assert_eq!(store.list(Filter::all()).await.len(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn only_the_owner_can_read_the_files() {
        use std::os::unix::fs::PermissionsExt;

        let store = on_disk("permissions");
        record(&store, Kind::Log, "secret", false, None);
        let Place::Disk { directory, .. } = &store.0.place else {
            unreachable!()
        };

        assert_eq!(
            fs::metadata(directory)
                .expect("the directory")
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        for file in hours_of(directory).values().flatten() {
            assert_eq!(
                fs::metadata(file).expect("the file").permissions().mode() & 0o777,
                0o600
            );
        }
    }
}
