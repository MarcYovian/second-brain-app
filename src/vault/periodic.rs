use std::fs;

use laravel::time::{Dates, Timestamp, ToSpan, civil::Date};
use serde::{Deserialize, Serialize};

use super::path::{Vault, VaultError, VaultPath};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeriodType {
    Daily,
    Weekly,
    Monthly,
    Quarterly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecentChange {
    pub path: String,
    pub modified_at: Timestamp,
}

/// Compute the canonical vault path for a periodic note on a given calendar date.
pub fn periodic_note_path(period: PeriodType, date: Date) -> VaultPath {
    let rel = match period {
        PeriodType::Daily => {
            format!("03_daily/{:04}-{:02}-{:02}.md", date.year(), date.month(), date.day())
        }
        PeriodType::Weekly => {
            let iso = date.iso_week_date();
            format!("03_daily/{:04}-W{:02}.md", iso.year(), iso.week())
        }
        PeriodType::Monthly => {
            format!("03_daily/{:04}-{:02}.md", date.year(), date.month())
        }
        PeriodType::Quarterly => {
            let quarter = ((date.month() - 1) / 3) + 1;
            format!("03_daily/{:04}-Q{quarter}.md", date.year())
        }
        PeriodType::Yearly => {
            format!("03_daily/{:04}.md", date.year())
        }
    };

    VaultPath::new(&rel).expect("periodic path is valid")
}

/// Return recently modified vault files within the last `days` days, newest first.
pub fn recent_changes(vault: &Vault, limit: usize, days: u64) -> Result<Vec<RecentChange>, VaultError> {
    if limit == 0 {
        return Ok(Vec::new());
    }

    let cutoff = if days > 0 {
        let clamped_days = i64::try_from(days).unwrap_or(3650).min(3650);
        Some(laravel::now().minus(clamped_days.days()).timestamp())
    } else {
        None
    };

    let files = vault.list_files(true, None)?;
    let mut changes = Vec::new();

    for vp in files {
        let (_, abs) = vault.resolve(vp.as_str())?;
        let meta = fs::metadata(&abs)?;
        let sys_modified = meta.modified()?;
        let Ok(modified_at) = Timestamp::try_from(sys_modified) else {
            continue;
        };

        if let Some(min_ts) = cutoff
            && modified_at < min_ts
        {
            continue;
        }

        changes.push(RecentChange {
            path: vp.to_string(),
            modified_at,
        });
    }

    changes.sort_by(|a, b| b.modified_at.cmp(&a.modified_at).then_with(|| a.path.cmp(&b.path)));
    changes.truncate(limit);
    Ok(changes)
}
