use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What a record is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An HTTP request the application answered.
    Request,
    /// A console command.
    Command,
    /// One attempt of a queued job.
    Job,
    /// A scheduled task.
    Schedule,
    /// A database query.
    Query,
    /// A cache operation.
    Cache,
    /// A Redis command or pipeline.
    Redis,
    /// An outgoing HTTP request.
    Http,
    /// An email rendered or sent.
    Mail,
    /// An SMS sent.
    Sms,
    /// A log line.
    Log,
    /// An error that was reported.
    Exception,
}

impl Kind {
    /// Every kind, in the order the dashboard lists them.
    pub const ALL: [Self; 12] = [
        Self::Request,
        Self::Command,
        Self::Job,
        Self::Schedule,
        Self::Exception,
        Self::Log,
        Self::Query,
        Self::Http,
        Self::Mail,
        Self::Sms,
        Self::Cache,
        Self::Redis,
    ];

    /// The kind's name, as it is written in JSON and in `MINI_SCOPE_IGNORE`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Request => "request",
            Self::Command => "command",
            Self::Job => "job",
            Self::Schedule => "schedule",
            Self::Query => "query",
            Self::Cache => "cache",
            Self::Redis => "redis",
            Self::Http => "http",
            Self::Mail => "mail",
            Self::Sms => "sms",
            Self::Log => "log",
            Self::Exception => "exception",
        }
    }

    /// The kind with a name, or `None` when there is none.
    pub fn of(name: &str) -> Option<Self> {
        let name = name.trim().to_ascii_lowercase();

        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether the kind is work that starts a batch: a request, command, job, or scheduled task.
    pub fn starts_a_batch(self) -> bool {
        matches!(
            self,
            Self::Request | Self::Command | Self::Job | Self::Schedule
        )
    }
}

/// One thing the application did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// What the record is of.
    pub kind: Kind,
    /// The record's ID. IDs sort by time.
    pub id: String,
    /// The ID of the request, job, command, or scheduled task this happened in. For those, it
    /// is their own ID. `None` for what happened outside of any.
    pub batch: Option<String>,
    /// When it started, in milliseconds since 1970.
    pub at: u64,
    /// How long it took, in milliseconds. Log lines and errors take no time.
    pub duration_ms: Option<f64>,
    /// Whether it failed: a `5xx` answer, a failed job, a query error, an `error` log line.
    pub failed: bool,
    /// The record in one line: `GET /orders`, the SQL, the log message.
    pub title: String,
    /// Everything else that is known about it.
    pub fields: Map<String, Value>,
}

const LONGEST_TITLE: usize = 500;
const LONGEST_VALUE: usize = 4000;
const MOST_FIELDS: usize = 40;

impl Record {
    /// Cuts the record down to a size that is safe to keep thousands of.
    pub(crate) fn within_limits(mut self) -> Self {
        self.title = shortened(&self.title, LONGEST_TITLE);

        let mut kept = Map::new();
        for (name, value) in std::mem::take(&mut self.fields)
            .into_iter()
            .take(MOST_FIELDS)
        {
            let value = match value {
                Value::String(text) if text.len() > LONGEST_VALUE => {
                    Value::String(shortened(&text, LONGEST_VALUE))
                }
                other => other,
            };
            kept.insert(name, value);
        }
        self.fields = kept;

        self
    }
}

fn shortened(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.to_owned();
    }
    let cut = (0..=most)
        .rev()
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or_default();

    format!("{}…", &text[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_found_by_name() {
        assert_eq!(Kind::of(" Query "), Some(Kind::Query));
        assert_eq!(Kind::of("nothing"), None);
        assert!(
            Kind::ALL
                .into_iter()
                .all(|kind| Kind::of(kind.name()) == Some(kind))
        );
    }

    #[test]
    fn a_record_is_cut_down_at_a_character() {
        let record = Record {
            kind: Kind::Log,
            id: "1".to_owned(),
            batch: None,
            at: 0,
            duration_ms: None,
            failed: false,
            title: "ü".repeat(400),
            fields: Map::new(),
        }
        .within_limits();

        assert_eq!(record.title.chars().count(), 251);
        assert!(record.title.ends_with('…'));
    }
}
