use super::*;
use rusqlite::{Connection, OpenFlags, params};
mod persistence;
pub(crate) use persistence::Checkpoint;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub id: i64,
    pub revision: i64,
    pub title: String,
    pub detail: String,
    pub status: Status,
    pub thread: Option<String>,
    pub updated: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Board {
    pub persistent: bool,
    pub checkpoints: Vec<Checkpoint>,
    pub review_limit: u32,
    pub reviews_used: u32,
    pub canvas: Canvas,
    pub issues: Vec<Issue>,
    pub tracked: Vec<String>,
}

pub struct Store(Connection);

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        let db = path(&root.canonicalize()?)?.with_file_name("project.sqlite3");
        let conn = Connection::open_with_flags(
            db,
            OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.busy_timeout(std::time::Duration::from_millis(500))?;
        conn.execute_batch(
            "PRAGMA trusted_schema=OFF;
            CREATE TABLE IF NOT EXISTS issues (
              id INTEGER PRIMARY KEY, revision INTEGER NOT NULL, title TEXT NOT NULL,
              detail TEXT NOT NULL, status TEXT NOT NULL, thread TEXT, updated INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS activity (
              id INTEGER PRIMARY KEY, thread TEXT NOT NULL, event TEXT NOT NULL,
              created INTEGER NOT NULL DEFAULT (unixepoch())
            );
            CREATE INDEX IF NOT EXISTS activity_by_thread ON activity(thread,id);
            CREATE TABLE IF NOT EXISTS reviews (
              id INTEGER PRIMARY KEY, created INTEGER NOT NULL DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS issue_reviews (
              issue INTEGER NOT NULL, revision INTEGER NOT NULL, attempt INTEGER NOT NULL,
              review INTEGER NOT NULL, PRIMARY KEY(issue,revision,attempt)
            );
            CREATE INDEX IF NOT EXISTS issue_reviews_by_review ON issue_reviews(review);
            CREATE TABLE IF NOT EXISTS reviewed_events (
              activity INTEGER NOT NULL, phase TEXT NOT NULL, review INTEGER NOT NULL,
              PRIMARY KEY(activity, phase)
            );
            CREATE TABLE IF NOT EXISTS requests (request TEXT PRIMARY KEY, created INTEGER NOT NULL DEFAULT (unixepoch()));
            CREATE TABLE IF NOT EXISTS metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        Ok(Self(conn))
    }

    pub fn board(root: &Path) -> Result<Board> {
        let canvas = read(root)?;
        Self::open(root)?.snapshot(canvas)
    }

    // Viewing workers must not initialize a project, create a canvas or
    // migrate the database as opening the Flash editor would.
    pub(crate) fn worker_board(root: &Path) -> Result<Option<Board>> {
        let mut db = root.canonicalize()?;
        for component in [".roder", "project", "project.sqlite3"] {
            db.push(component);
            let meta = match db.symlink_metadata() {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            ensure!(
                if component == "project.sqlite3" {
                    meta.is_file()
                } else {
                    meta.is_dir()
                },
                "Invalid project path: {}",
                db.display()
            );
        }
        let conn = Connection::open_with_flags(
            db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        conn.busy_timeout(std::time::Duration::from_millis(500))?;
        conn.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
        Self(conn).snapshot(Canvas::default()).map(Some)
    }

    fn snapshot(&self, canvas: Canvas) -> Result<Board> {
        let store = self;
        let mut stmt = store.0.prepare(
            "SELECT id,revision,title,detail,status,thread,updated FROM issues ORDER BY id DESC",
        )?;
        let mut rows = stmt.query([])?;
        let mut issues = vec![];
        while let Some(r) = rows.next()? {
            issues.push(Issue {
                id: r.get(0)?,
                revision: r.get(1)?,
                title: r.get(2)?,
                detail: r.get(3)?,
                status: serde_json::from_value(r.get::<_, String>(4)?.into())?,
                thread: r.get(5)?,
                updated: r.get(6)?,
            });
        }
        let tracked = store
            .0
            .prepare("SELECT thread FROM activity GROUP BY thread ORDER BY max(id) DESC")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Board {
            persistent: store.persistent()?,
            checkpoints: store.checkpoints()?,
            review_limit: store.review_limit()?,
            reviews_used: store.reviews_used()?,
            canvas,
            issues,
            tracked,
        })
    }

    pub fn issue(&self, issue: &Issue) -> Result<(i64, i64)> {
        ensure!(
            !issue.title.trim().is_empty()
                && issue.title.len() <= 512
                && issue.detail.len() <= 8192,
            "Invalid issue title or description"
        );
        let status = serde_json::to_value(issue.status)?;
        let status = status.as_str().context("Invalid status")?;
        if issue.id == 0 {
            self.0.execute("INSERT INTO issues(revision,title,detail,status,thread,updated) VALUES(1,?,?,?,?,unixepoch())",
                params![issue.title,issue.detail,status,issue.thread])?;
            return Ok((self.0.last_insert_rowid(), 1));
        }
        // Identical writes must not restart persistent review backoff.
        let revision = self.0.query_row(
            "UPDATE issues SET
                revision=revision+((title,detail,status,thread) IS NOT (?1,?2,?3,?4)),
                updated=CASE WHEN (title,detail,status,thread) IS (?1,?2,?3,?4) THEN updated ELSE unixepoch() END,
                title=?1,detail=?2,status=?3,thread=?4
             WHERE id=?5 AND revision=?6 RETURNING revision",
            params![issue.title,issue.detail,status,issue.thread,issue.id,issue.revision],
            |row|row.get(0)
        ).context("Issue changed or unavailable; refresh before editing")?;
        Ok((issue.id, revision))
    }

    pub fn set_review_limit(&self, limit: u32) -> Result<()> {
        ensure!(matches!(limit, 0 | 6 | 24 | 96), "Invalid review limit");
        self.0.execute(
            "INSERT OR REPLACE INTO metadata(key,value) VALUES('review_limit',?)",
            [limit.to_string()],
        )?;
        Ok(())
    }

    pub(crate) fn review_limit(&self) -> Result<u32> {
        let limit = self.0.query_row(
            "SELECT coalesce((SELECT value FROM metadata WHERE key='review_limit'),'24')",
            [],
            |r| r.get::<_, String>(0),
        )?;
        Ok(match limit.as_str() {
            "6" => 6,
            "24" => 24,
            "96" => 96,
            _ => 0,
        })
    }

    pub(crate) fn reviews_used(&self) -> Result<u32> {
        Ok(self.0.query_row(
            "SELECT count(*) FROM reviews WHERE created>=unixepoch('now','start of day')",
            [],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn pending(&self) -> Result<std::collections::HashMap<String, (i64, bool)>> {
        Ok(self.0.prepare("SELECT thread,id,EXISTS(SELECT 1 FROM reviewed_events e WHERE e.activity=a.id AND phase='attention') FROM activity a WHERE id IN
            (SELECT max(id) FROM activity GROUP BY thread) AND event IN ('project_create','project_send')
            AND NOT EXISTS (SELECT 1 FROM reviewed_events e WHERE e.activity=a.id AND phase='finished')")?
            .query_map([], |r| Ok((r.get(0)?,(r.get(1)?,r.get(2)?))))?.collect::<rusqlite::Result<_>>()?)
    }

    // Reserve before the RPC. A second window must not dispatch the same wake.
    pub(crate) fn reserve(
        &mut self,
        events: &[(i64, &str)],
        checks: &[Checkpoint],
    ) -> Result<Option<i64>> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.0,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if (events.is_empty() && checks.is_empty())
            || self.reviews_used()? >= self.review_limit()?
        {
            return Ok(None);
        }
        if !checks.is_empty() && !self.persistent()? {
            return Ok(None);
        }
        tx.execute("INSERT INTO reviews DEFAULT VALUES", [])?;
        let review = tx.last_insert_rowid();
        for check in checks {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO issue_reviews(issue,revision,attempt,review)
                 SELECT id,revision,?,? FROM issues WHERE id=? AND revision=? AND status='doing'",
                params![check.attempt, review, check.issue, check.revision],
            )?;
            if inserted == 0 {
                return Ok(None);
            }
        }
        for &(activity, phase) in events {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO reviewed_events(activity,phase,review)
                SELECT id,?,? FROM activity a WHERE a.id=? AND NOT EXISTS
                (SELECT 1 FROM activity newer WHERE newer.thread=a.thread AND newer.id>a.id)",
                params![phase, review, activity],
            )?;
            if inserted == 0 {
                return Ok(None);
            }
        }
        tx.commit()?;
        Ok(Some(review))
    }

    pub(crate) fn retry_review(&mut self, review: i64) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM issue_reviews WHERE review=?", [review])?;
        tx.execute("DELETE FROM reviewed_events WHERE review=?", [review])?;
        tx.execute("DELETE FROM reviews WHERE id=?", [review])?;
        tx.commit()?;
        Ok(())
    }

    // Daemon notifications can reach several windows attached to one thread.
    pub(crate) fn claim(&self, request: &str) -> Result<bool> {
        Ok(self.0.execute(
            "INSERT OR IGNORE INTO requests(request) VALUES(?)",
            [request],
        )? == 1)
    }

    pub(crate) fn track(&self, thread: &str, event: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO activity(thread,event) VALUES(?,?)",
            [thread, event],
        )?;
        Ok(())
    }

    pub(crate) fn manager(&self, thread: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO metadata(key,value) VALUES('manager',?)",
            [thread],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviews_share_daily_quota_and_deduplicate_across_windows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut first = Store::open(dir.path())?;
        let mut second = Store::open(dir.path())?;
        assert_eq!(first.review_limit()?, 24);
        first.set_review_limit(6)?;
        assert_eq!(second.review_limit()?, 6);
        assert!(first.set_review_limit(500).is_err());
        first.track("a", "project_send")?;
        first.track("b", "project_create")?;
        let pending = second.pending()?;
        let a = pending["a"].0;
        let b = pending["b"].0;
        let batch = [(a, "attention"), (b, "finished")];
        let attempt = first.reserve(&batch, &[])?.unwrap();
        assert!(second.reserve(&batch, &[])?.is_none());
        first.retry_review(attempt)?;
        assert_eq!(second.reviews_used()?, 0);
        assert!(second.reserve(&batch, &[])?.is_some());
        assert_eq!(first.pending()?["a"], (a, true));
        assert!(first.reserve(&[(a, "finished")], &[])?.is_some());
        assert!(second.pending()?.is_empty());
        for i in 2..=6 {
            first.track("a", "project_send")?;
            let event = first.pending()?["a"].0;
            assert_eq!(
                second.reserve(&[(event, "finished")], &[])?.is_some(),
                i < 6
            );
        }
        first.set_review_limit(0)?;
        first.set_review_limit(6)?;
        assert_eq!(second.reviews_used()?, 6);
        first
            .0
            .execute("UPDATE reviews SET created=unixepoch('now','-1 day')", [])?;
        assert_eq!(second.reviews_used()?, 0);
        Ok(())
    }
    #[test]
    fn issues_are_versioned_and_scoped() -> Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let store = Store::open(a.path())?;
        let (id, _) = store.issue(&Issue {
            id: 0,
            revision: 0,
            title: "Check build".into(),
            detail: String::new(),
            status: Status::Todo,
            thread: Some("worker".into()),
            updated: 0,
        })?;
        assert!(store.claim("request")?);
        store.track("worker", "project_send")?;
        drop(store);
        let board = Store::board(a.path())?;
        assert_eq!(board.tracked, ["worker"]);
        let mut issue = board.issues[0].clone();
        assert_eq!(issue.id, id);
        issue.status = Status::Done;
        let store = Store::open(a.path())?;
        assert!(!store.claim("request")?);
        let event = store.pending()?["worker"].0;
        let mut store = store;
        assert!(store.reserve(&[(event, "finished")], &[])?.is_some());
        assert!(store.pending()?.is_empty());
        store.issue(&issue)?;
        assert!(store.issue(&issue).is_err());
        assert!(Store::board(b.path())?.issues.is_empty());
        Ok(())
    }
}
