//! A single writer under the workspace daemon lock. Only pending prompts live
//! here. Polling and reordering never have to decode or rewrite attachments.
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;
use std::{collections::HashSet, path::Path};

pub(super) struct Store(Connection);

pub(super) struct Entry {
    pub id: i64,
    pub display: String,
    pub input: Value,
    pub error: Option<String>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).context("Opening the Flash follow-up queue")?;
        db.execute_batch(
            "PRAGMA synchronous = FULL;
             PRAGMA secure_delete = ON;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS queued (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 thread TEXT NOT NULL,
                 position INTEGER NOT NULL,
                 display TEXT NOT NULL,
                 error TEXT
             );
             CREATE TABLE IF NOT EXISTS queued_inputs (
                 id INTEGER PRIMARY KEY REFERENCES queued(id) ON DELETE CASCADE,
                 input TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS queue_order ON queued(thread, position);
             CREATE TABLE IF NOT EXISTS in_flight (
                 id INTEGER PRIMARY KEY REFERENCES queued(id) ON DELETE CASCADE,
                 turn TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS queue_wait (
                 thread TEXT PRIMARY KEY,
                 turn TEXT NOT NULL
             );",
        )?;
        Ok(Self(db))
    }

    pub fn is_empty(&self) -> Result<bool> {
        Ok(self
            .0
            .query_row("SELECT NOT EXISTS(SELECT 1 FROM queued)", [], |r| r.get(0))?)
    }

    pub fn threads(&self) -> Result<HashSet<String>> {
        Ok(self
            .0
            .prepare("SELECT DISTINCT thread FROM queued")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn ready_threads(&self) -> Result<Vec<String>> {
        // A failed first delivery blocks later messages in the same thread.
        Ok(self
            .0
            .prepare(
                "SELECT thread FROM queued q WHERE error IS NULL AND NOT EXISTS (
                SELECT 1 FROM queued earlier
                WHERE earlier.thread = q.thread AND earlier.position < q.position
             ) UNION SELECT thread FROM queued JOIN in_flight USING(id)",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn admitted(&self, thread: &str, id: i64, turn: &str) -> Result<()> {
        let count = self.0.execute(
            "INSERT INTO in_flight(id,turn) SELECT id,?3 FROM queued WHERE thread=?1 AND id=?2",
            params![thread, id, turn],
        )?;
        anyhow::ensure!(count == 1, "Missing admitted prompt");
        Ok(())
    }

    pub fn pending_turns(&self, thread: &str) -> Result<Vec<String>> {
        Ok(self.0.prepare("SELECT turn FROM queued JOIN in_flight USING(id) WHERE thread=?1 UNION SELECT turn FROM queue_wait WHERE thread=?1")?
            .query_map([thread], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn settle(&mut self, thread: &str, turn: &str, completed: bool) -> Result<()> {
        let tx = self.0.transaction()?;
        let waiting = tx.execute(
            "DELETE FROM queue_wait WHERE thread=?1 AND turn=?2",
            params![thread, turn],
        )?;
        if waiting != 0 && !completed {
            tx.execute("UPDATE queued SET error='Paused · Edit and save to retry' WHERE error IS NULL AND id=(SELECT id FROM queued WHERE thread=?1 ORDER BY position LIMIT 1)", [thread])?;
        }
        if completed {
            tx.execute("DELETE FROM queued WHERE thread=?1 AND id IN (SELECT id FROM in_flight WHERE turn=?2)", params![thread,turn])?;
        } else {
            // A steered prompt can be behind other waiting work. Restore all
            // affected prompts at the front, preserving their relative order.
            tx.execute("UPDATE queued SET error='Paused · Edit and save to retry', position=position-(SELECT MAX(position)-MIN(position)+1 FROM queued WHERE thread=?1)
                WHERE thread=?1 AND id IN (SELECT id FROM in_flight WHERE turn=?2)", params![thread,turn])?;
            tx.execute("DELETE FROM in_flight WHERE turn=?2 AND id IN (SELECT id FROM queued WHERE thread=?1)",params![thread,turn])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn add(
        &mut self,
        thread: &str,
        display: &str,
        input: &[Value],
        after: Option<&str>,
    ) -> Result<()> {
        let input = serde_json::to_string(input)?;
        let tx = self.0.transaction()?;
        if let Some(turn) = after {
            tx.execute("INSERT OR REPLACE INTO queue_wait(thread,turn) SELECT ?1,?2 WHERE NOT EXISTS(SELECT 1 FROM queued WHERE thread=?1)",params![thread,turn])?;
        }
        tx.execute(
            "INSERT INTO queued(thread, position, display)
             SELECT ?1, COALESCE(MAX(position) + 1, 0), ?2 FROM queued WHERE thread = ?1",
            params![thread, display],
        )?;
        tx.execute(
            "INSERT INTO queued_inputs(id, input) VALUES (?1, ?2)",
            params![tx.last_insert_rowid(), input],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn edit_token(&self) -> Result<String> {
        Ok(self
            .0
            .query_row("SELECT hex(randomblob(16))", [], |r| r.get(0))?)
    }

    pub fn replace(&mut self, thread: &str, id: i64, display: &str, input: &[Value]) -> Result<()> {
        let tx = self.0.transaction()?;
        let updated = tx.execute(
            "UPDATE queued SET display = ?1, error = NULL WHERE thread = ?2 AND id = ?3",
            params![display, thread, id],
        )?;
        anyhow::ensure!(updated == 1, "Prompt already dispatched or removed");
        let updated = tx.execute(
            "UPDATE queued_inputs SET input = ?1 WHERE id = ?2",
            params![serde_json::to_string(input)?, id],
        )?;
        anyhow::ensure!(updated == 1, "Missing queued input");
        tx.commit()?;
        Ok(())
    }

    pub fn rows(&self, thread: &str) -> Result<Vec<(i64, String)>> {
        Ok(self
            .0
            .prepare("SELECT id, display, error FROM queued WHERE thread = ?1 AND id NOT IN (SELECT id FROM in_flight) ORDER BY position")?
            .query_map([thread], |r| {
                let display: String = r.get(1)?;
                let error: Option<String> = r.get(2)?;
                Ok((
                    r.get(0)?,
                    match error {
                        Some(err) => format!("{err} · {display}"),
                        None => display,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn head(&self, thread: &str) -> Result<Option<Entry>> {
        let id: Option<i64> = self
            .0
            .query_row(
                "SELECT id FROM queued WHERE thread = ?1 ORDER BY position LIMIT 1",
                [thread],
                |r| r.get(0),
            )
            .optional()?;
        id.map(|id| self.prompt(thread, id)).transpose()
    }

    pub fn prompt(&self, thread: &str, id: i64) -> Result<Entry> {
        let (display, error, input): (_, _, String) = self
            .0
            .query_row(
                "SELECT display, error, input FROM queued JOIN queued_inputs USING (id)
                 WHERE thread = ?1 AND id = ?2 AND id NOT IN (SELECT id FROM in_flight)",
                params![thread, id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .context("Prompt already dispatched or removed")?;
        Ok(Entry {
            id,
            display,
            input: serde_json::from_str(&input)?,
            error,
        })
    }

    pub fn move_prompt(&mut self, thread: &str, id: i64, target: i64, after: bool) -> Result<()> {
        let tx = self.0.transaction()?;
        let mut ids = tx
            .prepare("SELECT id FROM queued WHERE thread = ?1 AND id NOT IN (SELECT id FROM in_flight) ORDER BY position")?
            .query_map([thread], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        let index = ids
            .iter()
            .position(|&n| n == id)
            .context("Prompt already dispatched or removed")?;
        let anchor = ids
            .iter()
            .position(|&n| n == target)
            .context("Target prompt already dispatched or removed")?;
        if index != anchor {
            ids.remove(index);
            ids.insert(
                anchor - usize::from(index < anchor) + usize::from(after),
                id,
            );
            let mut update = tx.prepare("UPDATE queued SET position = ?1 WHERE id = ?2")?;
            let first: i64 = tx.query_row("SELECT COALESCE(MAX(position)+1,0) FROM queued JOIN in_flight USING(id) WHERE thread=?1", [thread], |row| row.get(0))?;
            for (position, id) in ids.into_iter().enumerate() {
                update.execute(params![first + i64::try_from(position)?, id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove(&self, thread: &str, id: i64) -> Result<()> {
        self.0.execute(
            "DELETE FROM queued WHERE thread = ?1 AND id = ?2",
            params![thread, id],
        )?;
        self.0.execute("DELETE FROM queue_wait WHERE thread=?1 AND NOT EXISTS(SELECT 1 FROM queued WHERE thread=?1)",[thread])?;
        Ok(())
    }

    pub fn set_error(&self, thread: &str, id: i64, message: Option<&str>) -> Result<()> {
        self.0.execute(
            "UPDATE queued SET error = ?1 WHERE thread = ?2 AND id = ?3",
            params![message, thread, id],
        )?;
        Ok(())
    }
}
