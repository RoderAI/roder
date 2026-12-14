//! PostgreSQL stores either inline bytes or a content-addressed reference.
//! All object I/O happens outside the transaction that publishes references.
use std::borrow::Cow;

use anyhow::{Result, ensure};

use crate::checkpoint;

#[cfg(feature = "s3")]
pub use object_store::{ObjectStore, aws::AmazonS3Builder};

#[derive(Clone, Default)]
pub enum PayloadStorage {
    #[default]
    Postgres,
    #[cfg(feature = "s3")]
    Objects(std::sync::Arc<dyn ObjectStore>),
}

// Inline text always starts with a JSON object/array. An external checkpoint
// retains the routing bit so a tool claim never loads the transcript.
const REF: &str = "@blob/v1/";
const MANAGED: &str = "@blob/v2/";
const STATE: u8 = 0x20;
pub(crate) const TOOL: u8 = STATE | 1;

#[derive(Debug)]
pub(crate) struct Unavailable;

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("payload store unavailable")
    }
}
impl std::error::Error for Unavailable {}

#[cfg(feature = "s3")]
fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

impl PayloadStorage {
    #[cfg(feature = "s3")]
    pub fn s3(builder: AmazonS3Builder) -> Result<Self> {
        Ok(Self::Objects(std::sync::Arc::new(builder.build()?)))
    }

    #[cfg(feature = "s3")]
    pub(crate) async fn put(
        pool: &sqlx_core::pool::Pool<sqlx_postgres::Postgres>,
        store: &dyn ObjectStore,
        bytes: Vec<u8>,
    ) -> Result<String> {
        // Never reuse physical keys: a delayed DELETE cannot affect a new upload.
        let reference = format!(
            "{MANAGED}{}-{}",
            digest(&bytes),
            uuid::Uuid::new_v4().simple()
        );
        let path = Self::managed_path(&reference)?;
        sqlx_core::query::query("INSERT INTO roder_durable_objects(ref) VALUES ($1)")
            .bind(&reference)
            .execute(pool)
            .await?;
        tokio::time::timeout(
            std::time::Duration::from_secs(300),
            store.put(&path, bytes.into()),
        )
        .await??;
        Ok(reference)
    }

    #[cfg(feature = "s3")]
    pub(crate) fn managed_path(reference: &str) -> Result<object_store::path::Path> {
        let key = reference
            .strip_prefix(MANAGED)
            .ok_or_else(|| anyhow::anyhow!("unmanaged object"))?;
        ensure!(
            key.len() == 97
                && key.as_bytes()[64] == b'-'
                && key
                    .bytes()
                    .enumerate()
                    .all(|(i, b)| i == 64 || b.is_ascii_hexdigit()),
            "invalid managed key"
        );
        Ok(object_store::path::Path::from(format!("roder/v2/{key}")))
    }

    pub(crate) async fn get(&self, reference: &str) -> Result<Vec<u8>> {
        match self {
            Self::Postgres => {
                let _ = reference;
                Err(Unavailable.into())
            }
            #[cfg(feature = "s3")]
            Self::Objects(store) => {
                use anyhow::Context;
                let (path, key) = if let Some(key) = reference.strip_prefix(REF) {
                    ensure!(
                        key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                        "invalid blob key"
                    );
                    (
                        object_store::path::Path::from(format!("roder/v1/{key}")),
                        key,
                    )
                } else {
                    (
                        Self::managed_path(reference)?,
                        &reference[MANAGED.len()..MANAGED.len() + 64],
                    )
                };
                let data = store
                    .get(&path)
                    .await
                    .context(Unavailable)?
                    .bytes()
                    .await
                    .context(Unavailable)?;
                ensure!(digest(&data) == key, "payload checksum mismatch");
                Ok(data.to_vec())
            }
        }
    }

    pub(crate) async fn write(
        &self,
        _pool: &sqlx_core::pool::Pool<sqlx_postgres::Postgres>,
        state: Vec<u8>,
        text: String,
    ) -> Result<(Vec<u8>, String)> {
        match self {
            Self::Postgres => Ok((state, text)),
            #[cfg(feature = "s3")]
            Self::Objects(store) => {
                let tag = if state[0] == checkpoint::V1_TOOL {
                    TOOL
                } else {
                    STATE
                };
                let (key, text) = tokio::try_join!(
                    Self::put(_pool, store.as_ref(), state),
                    Self::put(_pool, store.as_ref(), text.into_bytes())
                )?;
                let mut reference = vec![tag];
                reference.extend_from_slice(key.as_bytes());
                Ok((reference, text))
            }
        }
    }

    pub(crate) async fn text<'a>(&self, raw: &'a str) -> Result<Cow<'a, str>> {
        if raw.starts_with(REF) || raw.starts_with(MANAGED) {
            Ok(Cow::Owned(String::from_utf8(self.get(raw).await?)?))
        } else {
            Ok(Cow::Borrowed(raw))
        }
    }

    pub(crate) async fn state(&self, raw: &[u8]) -> Result<crate::State> {
        Ok(self.state_with_size(raw).await?.0)
    }

    pub(crate) async fn state_with_size(&self, raw: &[u8]) -> Result<(crate::State, usize)> {
        if let [tag @ (STATE | TOOL), key @ ..] = raw {
            let bytes = self.get(std::str::from_utf8(key)?).await?;
            let state = checkpoint::decode(&bytes)?;
            ensure!(
                (*tag == STATE) == state.pending.is_empty(),
                "invalid object routing flag"
            );
            Ok((state, bytes.len()))
        } else {
            Ok((checkpoint::decode(raw)?, raw.len()))
        }
    }
}

#[cfg(all(test, feature = "s3"))]
#[tokio::test]
async fn rejects_corrupt_object_and_distinguishes_missing_storage() -> Result<()> {
    let store = std::sync::Arc::new(object_store::memory::InMemory::new());
    let payloads = PayloadStorage::Objects(store.clone());
    let key = digest(b"original");
    let reference = format!("{REF}{key}");
    let error = payloads.text(&reference).await.unwrap_err();
    assert!(error.is::<Unavailable>());
    let path = object_store::path::Path::from(format!("roder/v1/{key}"));
    store.put(&path, "wrong".into()).await?;
    let error = payloads.text(&reference).await.unwrap_err();
    assert_eq!(error.to_string(), "payload checksum mismatch");
    Ok(())
}
