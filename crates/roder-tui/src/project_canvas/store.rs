use super::*;
use rusqlite::{Connection, OpenFlags, params};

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
            CREATE TABLE IF NOT EXISTS requests (request TEXT PRIMARY KEY, created INTEGER NOT NULL DEFAULT (unixepoch()));
            CREATE TABLE IF NOT EXISTS metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        Ok(Self(conn))
    }

    pub fn board(root: &Path) -> Result<Board> {
        let canvas = read(root)?;
        let store = Self::open(root)?;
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
            canvas,
            issues,
            tracked,
        })
    }

    pub fn issue(&self, issue: &Issue) -> Result<i64> {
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
            return Ok(self.0.last_insert_rowid());
        }
        let changed = self.0.execute("UPDATE issues SET revision=revision+1,title=?,detail=?,status=?,thread=?,updated=unixepoch() WHERE id=? AND revision=?",
            params![issue.title,issue.detail,status,issue.thread,issue.id,issue.revision])?;
        ensure!(changed == 1, "Issue changed; refresh before editing");
        Ok(issue.id)
    }

    pub(crate) fn pending(&self) -> Result<HashSet<String>> {
        Ok(self.0.prepare("SELECT thread FROM activity WHERE id IN
            (SELECT max(id) FROM activity GROUP BY thread) AND event IN ('project_create','project_send')")?
            .query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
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
    fn issues_are_versioned_and_scoped() -> Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let store = Store::open(a.path())?;
        let id = store.issue(&Issue {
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
        assert!(store.pending()?.contains("worker"));
        store.track("worker", "reviewed")?;
        assert!(store.pending()?.is_empty());
        store.issue(&issue)?;
        assert!(store.issue(&issue).is_err());
        assert!(Store::board(b.path())?.issues.is_empty());
        Ok(())
    }
}
