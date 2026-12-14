use super::*;

const HOUR: i64 = 3600;

/// An issue revision is the checkpoint. Never place folder-controlled prose
/// in the developer message of an automatic turn.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Checkpoint {
    pub issue: i64,
    pub revision: i64,
    pub attempt: i64,
    pub next_check: i64,
    pub deadline: i64,
    #[serde(skip)]
    pub thread: Option<String>,
}

fn schedule(now: i64, updated: i64, last: i64, attempt: i64) -> (i64, i64) {
    // A rolling work horizon, not an extension of the project credit limit.
    let elapsed = now.saturating_sub(updated).max(0);
    let window = updated.saturating_add(elapsed / (12 * HOUR) * (12 * HOUR));
    let delay = match attempt {
        0 => 120,
        1 => 600,
        2 => HOUR,
        3 => 4 * HOUR,
        _ => 12 * HOUR,
    };
    (last.saturating_add(delay), window.saturating_add(24 * HOUR))
}

impl Store {
    pub fn persistent(&self) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT coalesce((SELECT value FROM metadata WHERE key='persistent'),'on')='on'",
            [],
            |r| r.get(0),
        )?)
    }

    pub fn set_persistent(&self, enabled: bool) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO metadata(key,value) VALUES('persistent',?)",
            [if enabled { "on" } else { "off" }],
        )?;
        Ok(())
    }

    pub(crate) fn checkpoints(&self) -> Result<Vec<Checkpoint>> {
        let mut stmt = self.0.prepare(
            "SELECT i.id,i.revision,i.thread,i.updated,coalesce(max(r.created),i.updated),
                    count(r.id),unixepoch()
             FROM issues i LEFT JOIN issue_reviews ir ON ir.issue=i.id AND ir.revision=i.revision
             LEFT JOIN reviews r ON r.id=ir.review
             WHERE i.status='doing' GROUP BY i.id ORDER BY i.id",
        )?;
        let mut checks = stmt
            .query_map([], |r| {
                let attempt = r.get(5)?;
                let (next_check, deadline) = schedule(r.get(6)?, r.get(3)?, r.get(4)?, attempt);
                Ok(Checkpoint {
                    issue: r.get(0)?,
                    revision: r.get(1)?,
                    thread: r.get(2)?,
                    attempt,
                    next_check,
                    deadline,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        checks.sort_by_key(|check| check.next_check);
        Ok(checks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_renews_only_on_twelve_hour_boundaries_and_checks_back_off() {
        for (attempt, delay) in [120, 600, 3600, 14400, 43200, 43200]
            .into_iter()
            .enumerate()
        {
            assert_eq!(schedule(100, 0, 50, attempt as i64), (50 + delay, 86400));
        }
        assert_eq!(schedule(43199, 0, 0, 0).1, 86400);
        assert_eq!(schedule(43200, 0, 0, 0).1, 129600);
        assert_eq!(schedule(86400, 0, 0, 0).1, 172800);
    }

    #[test]
    fn checkpoint_survives_reopening_and_rechecks_state_at_dispatch() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(folder.path())?;
        assert!(store.persistent()?);
        store.issue(&Issue {
            id: 0,
            revision: 0,
            status: Status::Doing,
            title: "Verify".into(),
            detail: "Check acceptance".into(),
            thread: None,
            updated: 0,
        })?;
        let checks = store.checkpoints()?;
        assert_eq!(checks.len(), 1);
        let mut second = Store::open(folder.path())?;
        second.set_persistent(false)?;
        assert!(store.reserve(&[], &checks)?.is_none());
        second.set_persistent(true)?;
        let token = store.reserve(&[], &checks)?.unwrap();
        assert!(second.reserve(&[], &checks)?.is_none());
        assert_eq!(second.checkpoints()?[0].attempt, 1);
        let same = Store::board(folder.path())?.issues.remove(0);
        assert_eq!(second.issue(&same)?, (same.id, same.revision));
        assert_eq!(store.checkpoints()?[0].attempt, 1);
        second.retry_review(token)?;
        assert_eq!(store.checkpoints()?, checks);
        let mut issue = Store::board(folder.path())?.issues.remove(0);
        issue.status = Status::Blocked;
        second.issue(&issue)?;
        assert!(store.reserve(&[], &checks)?.is_none());
        assert!(store.checkpoints()?.is_empty());
        assert_eq!(store.reviews_used()?, 0);
        Ok(())
    }
}
