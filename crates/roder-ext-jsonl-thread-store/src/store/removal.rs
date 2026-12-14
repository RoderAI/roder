use anyhow::{Context, ensure};
use roder_api::thread::{ThreadMutation, validate_saved_thread_id};
use tokio::fs;

use super::{JsonlThreadStore, ThreadId, ThreadIndexChange, ThreadMetadata, archived_threads_root};

pub(super) enum Disposition {
    Archive,
    Delete,
}

impl JsonlThreadStore {
    pub(super) async fn check_thread_mutation(
        &self,
        id: &ThreadId,
        mutation: ThreadMutation,
    ) -> anyhow::Result<()> {
        validate_saved_thread_id(id)?;
        ensure!(id != "discovery-state", "reserved thread directory");
        if mutation == ThreadMutation::GoalWrite {
            self.ensure_thread_not_archived(id)?;
        }
        for dir in [&self.base_path, &self.thread_dir(id)] {
            match fs::symlink_metadata(dir).await {
                Ok(meta) => ensure!(meta.is_dir(), "invalid thread directory"),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error.into()),
            }
        }
        let mut entries = fs::read_dir(self.thread_dir(id)).await?;
        while let Some(entry) = entries.next_entry().await? {
            ensure!(
                !entry.file_type().await?.is_symlink(),
                "invalid link in saved thread"
            );
        }
        if mutation == ThreadMutation::SavedConversation {
            self.saved_metadata(id).await?;
        }
        Ok(())
    }

    async fn saved_metadata(&self, id: &ThreadId) -> anyhow::Result<ThreadMetadata> {
        let path = self.thread_dir(id).join("metadata.json");
        ensure!(
            fs::symlink_metadata(&path).await?.is_file(),
            "invalid thread metadata"
        );
        let metadata: ThreadMetadata = serde_json::from_slice(&fs::read(path).await?)?;
        ensure!(&metadata.thread_id == id, "mismatched thread metadata");
        Ok(metadata)
    }

    pub(super) async fn remove_saved_thread(
        &self,
        id: &ThreadId,
        disposition: Disposition,
    ) -> anyhow::Result<bool> {
        self.check_thread_mutation(id, ThreadMutation::SavedConversation)
            .await?;
        if !self.thread_dir(id).try_exists()? {
            return Ok(false);
        }
        let id = id.clone();
        self.mutate_thread_index(move |store| async move {
            let source = store.thread_dir(&id);
            if !source.try_exists()? {
                return Ok((false, ThreadIndexChange::None));
            }
            ensure!(
                fs::symlink_metadata(&source).await?.is_dir(),
                "invalid thread directory"
            );
            let metadata = store.saved_metadata(&id).await?;
            let dir = fs::canonicalize(&source).await?;
            for workspace in std::iter::once(std::path::Path::new(&metadata.workspace)).chain(
                metadata
                    .workspace_fork
                    .as_ref()
                    .map(|fork| fork.workspace.as_path()),
            ) {
                let workspace = fs::canonicalize(workspace)
                    .await
                    .unwrap_or_else(|_| workspace.to_owned());
                ensure!(
                    !workspace.starts_with(&dir),
                    "thread directory contains its workspace"
                );
            }

            let root = archived_threads_root(&store.base_path);
            fs::create_dir_all(&root).await?;
            ensure!(
                fs::symlink_metadata(&root).await?.is_dir(),
                "invalid archive root"
            );
            let archive = store.archived_thread_dir(&id);
            ensure!(!archive.try_exists()?, "archived thread already exists");
            match disposition {
                Disposition::Archive => fs::rename(&source, &archive)
                    .await
                    .context("archive thread")?,
                Disposition::Delete => {
                    // Reserve the ID before removing the live directory. The empty
                    // archive entry prevents late writes from resurrecting the thread.
                    fs::create_dir(&archive).await?;
                    let trash = archive.join("deleting");
                    if let Err(error) = fs::rename(&source, &trash).await {
                        let _ = fs::remove_dir(&archive).await;
                        return Err(error).context("retire thread");
                    }
                    fs::remove_dir_all(trash)
                        .await
                        .context("delete saved thread data")?;
                }
            }
            Ok((true, ThreadIndexChange::Remove(id)))
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use roder_api::thread::ThreadStore;
    use roder_api::transcript::{TranscriptItem, UserMessage};
    use time::OffsetDateTime;
    use tokio::fs;

    use super::super::tests::{TestStore, test_metadata, transcript_item_event};

    #[tokio::test]
    async fn delete_removes_conversation_but_reserves_id_against_late_writes() {
        let env = TestStore::new("delete");
        let store = &env.store;
        let id = String::from("saved");
        let now = OffsetDateTime::UNIX_EPOCH;
        let metadata = test_metadata(&id, Some("saved"), now);
        store.create_thread(metadata.clone()).await.unwrap();
        let event = transcript_item_event(
            1,
            &id,
            "turn",
            TranscriptItem::UserMessage(UserMessage::text("hello")),
            now,
        );
        store.append_event(&id, &event).await.unwrap();
        assert!(store.delete_thread(&id).await.unwrap());
        assert!(!store.delete_thread(&id).await.unwrap());
        assert!(store.list_threads().await.unwrap().is_empty());
        assert!(store.load_thread(&id).await.unwrap().is_none());
        assert!(store.append_event(&id, &event).await.is_err());
        let record = roder_api::lifecycle::turn_lifecycle_corruption_marker(id.clone(), 1);
        assert!(store.append_extension_state(&id, &record).await.is_err());
        assert!(store.update_thread_metadata(metadata).await.is_err());
        assert!(!store.thread_dir(&id).exists());
        assert!(
            fs::read_dir(store.archived_thread_dir(&id))
                .await
                .unwrap()
                .next_entry()
                .await
                .unwrap()
                .is_none()
        );
    }

    #[tokio::test]
    async fn removal_checks_ids_metadata_and_workspace_ownership() {
        let env = TestStore::new("bad-id");
        let store = &env.store;
        let id = String::from("active");
        let mut metadata = test_metadata(&id, None, OffsetDateTime::UNIX_EPOCH);
        store.create_thread(metadata.clone()).await.unwrap();
        for invalid in [
            "discovery-state",
            "",
            ".",
            "..",
            "runtime",
            "*",
            "../active",
            "/active",
            "a\\b",
            "active/..",
        ] {
            assert!(store.delete_thread(&invalid.to_string()).await.is_err());
            assert!(store.archive_thread(&invalid.to_string()).await.is_err());
        }
        let dir = store.thread_dir(&id);
        let workspace = dir.join("checkout");
        fs::create_dir(&workspace).await.unwrap();
        metadata.workspace = workspace.display().to_string();
        store
            .update_thread_metadata(metadata.clone())
            .await
            .unwrap();
        assert!(store.delete_thread(&id).await.is_err());
        metadata.thread_id = "mismatch".to_string();
        fs::write(
            dir.join("metadata.json"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .await
        .unwrap();
        assert!(store.delete_thread(&id).await.is_err());
        assert!(dir.join("metadata.json").exists());
        assert!(workspace.exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn archive_and_delete_never_follow_symlinks() {
        use std::os::unix::fs::symlink;
        let env = TestStore::new("symlink");
        let store = &env.store;
        let id = String::from("active");
        store
            .create_thread(test_metadata(&id, None, OffsetDateTime::UNIX_EPOCH))
            .await
            .unwrap();
        let dir = store.thread_dir(&id);
        let alias = String::from("alias");
        symlink(&dir, store.thread_dir(&alias)).unwrap();
        assert!(store.archive_thread(&alias).await.is_err());
        assert!(store.delete_thread(&alias).await.is_err());
        let metadata = dir.join("metadata.json");
        symlink(&metadata, dir.join("events.jsonl")).unwrap();
        assert!(store.delete_thread(&id).await.is_err());
        fs::remove_file(dir.join("events.jsonl")).await.unwrap();
        symlink(&dir, super::archived_threads_root(&store.base_path)).unwrap();
        assert!(store.delete_thread(&id).await.is_err());
        assert!(metadata.exists());
    }
}
