use laravel::console::{Console, command};

use crate::record::Kind;
use crate::store::Store;

/// `mini-scope:status`: how many records there are of each kind.
#[command("mini-scope:status")]
pub async fn status(console: &mut Console) -> laravel::Result<()> {
    let store = laravel::container::resolve::<Store>().await?;
    let counts = store.counts().await;

    let rows: Vec<[String; 3]> = Kind::ALL
        .into_iter()
        .map(|kind| {
            let count = counts.get(&kind).copied().unwrap_or_default();
            [
                kind.name().to_owned(),
                count.total.to_string(),
                count.failed.to_string(),
            ]
        })
        .collect();
    console.table(["Kind", "Records", "Failed"], rows);

    Ok(())
}

/// `mini-scope:prune`: deletes the records older than `MINI_SCOPE_KEEP_HOURS`. The application
/// does it every hour by itself.
#[command("mini-scope:prune")]
pub async fn prune(console: &mut Console) -> laravel::Result<()> {
    let store = laravel::container::resolve::<Store>().await?;
    let files = store.prune().await;

    console.success(format!("Pruned {files} old files."));

    Ok(())
}

/// `mini-scope:clear`: deletes every record.
#[command("mini-scope:clear")]
pub async fn clear(console: &mut Console) -> laravel::Result<()> {
    let store = laravel::container::resolve::<Store>().await?;
    store.clear().await;

    console.success("Cleared every record.");

    Ok(())
}
