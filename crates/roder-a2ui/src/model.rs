//! JSON Pointer writes shared by server patches, form fields and setData.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) struct Model {
    pub data: Value,
    // A write from the agent can replace a parent of an edited property.
    // Remember the individual paths, not the whole parent object.
    owned: BTreeSet<String>,
    // A removed index is reused by the next row. Protect list snapshots
    // separately, so an agent can still patch individual surviving rows.
    edited_lists: BTreeSet<String>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            data: json!({}),
            owned: BTreeSet::new(),
            edited_lists: BTreeSet::new(),
        }
    }
}

fn within(child: &str, parent: &str) -> bool {
    child == parent
        || child
            .strip_prefix(parent)
            .is_some_and(|tail| tail.starts_with('/'))
}

pub(super) struct Removal<'a> {
    parent: &'a str,
    index: usize,
}

impl Removal<'_> {
    pub fn rebase(&self, path: String) -> Option<String> {
        if let Some(rest) = path
            .strip_prefix(self.parent)
            .and_then(|s| s.strip_prefix('/'))
        {
            let (index, suffix) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
            if let Ok(index) = index.parse::<usize>() {
                if index == self.index {
                    return None;
                }
                if index > self.index {
                    return Some(format!("{}/{}{}", self.parent, index - 1, suffix));
                }
            }
        }
        Some(path)
    }
}

impl Model {
    pub fn edit(&mut self, path: &str, value: Value) -> Result<()> {
        self.user_write(path, Some(value))?;
        Ok(())
    }

    /// A null setData removes the property. Remember the deletion so a later
    /// snapshot cannot silently restore the agent's initial value.
    pub fn set_data<'a>(&mut self, path: &'a str, value: Value) -> Result<Option<Removal<'a>>> {
        self.user_write(path, (!value.is_null()).then_some(value))
    }

    fn user_write<'a>(
        &mut self,
        path: &'a str,
        value: Option<Value>,
    ) -> Result<Option<Removal<'a>>> {
        let removal = self.removal(path, &value)?;
        let mut next = self.data.clone();
        write(&mut next, path, value)?;
        ensure!(
            serde_json::to_vec(&next)?.len() <= 1024 * 1024,
            "surface data too large"
        );
        if let Some(r) = &removal {
            self.rebase(r);
            self.edited_lists.insert(r.parent.to_owned());
        } else {
            let path = if let Some(parent) = path.strip_suffix("/-")
                && let Some(array) = self.data.pointer(parent).and_then(Value::as_array)
            {
                format!("{parent}/{}", array.len())
            } else {
                path.to_owned()
            };
            self.owned.retain(|old| !within(old, &path));
            self.edited_lists.retain(|old| !within(old, &path));
            self.owned.insert(path);
        }
        self.data = next;
        Ok(removal)
    }

    fn removal<'a>(&self, path: &'a str, value: &Option<Value>) -> Result<Option<Removal<'a>>> {
        if value.is_none()
            && let Some((parent, idx)) = path.rsplit_once('/')
            && self.data.pointer(parent).is_some_and(Value::is_array)
        {
            return Ok(Some(Removal {
                parent,
                index: idx.parse()?,
            }));
        }
        Ok(None)
    }

    fn rebase(&mut self, removal: &Removal<'_>) {
        for paths in [&mut self.owned, &mut self.edited_lists] {
            *paths = std::mem::take(paths)
                .into_iter()
                .filter_map(|p| removal.rebase(p))
                .collect();
        }
    }

    // A whole-list replacement can reorder or remove items. JSON Pointer
    // indices cannot identify the same item in a new list. Preserve that
    // list as a unit, while still accepting patches targeting specific rows.
    fn protected_path<'a>(
        &self,
        patch: &str,
        replacement: Option<&Value>,
        edited: &'a str,
    ) -> &'a str {
        edited[patch.len()..]
            .match_indices('/')
            .map(|(i, _)| &edited[..patch.len() + i])
            .find(|prefix| {
                // If the agent replaces an object containing edits with a
                // scalar or array, restore that object at the type boundary.
                self.data.pointer(prefix).is_some_and(Value::is_array)
                    || replacement
                        .and_then(|v| v.pointer(&prefix[patch.len()..]))
                        .is_some_and(|v| !v.is_object())
            })
            .unwrap_or(edited)
    }

    // Agent batches already operate on a transaction copy of the document.
    // Protect edited descendants without cloning the full model per write.
    pub fn patch<'a>(
        &mut self,
        path: &'a str,
        value: Option<Value>,
    ) -> Result<Option<Removal<'a>>> {
        let path = if path == "/" { "" } else { path };
        if self.owned.iter().any(|p| within(path, p)) {
            return Ok(None);
        }
        let removal = self.removal(path, &value)?;
        let keep = self
            .owned
            .iter()
            .chain(&self.edited_lists)
            .filter(|p| within(p, path))
            .map(|p| self.protected_path(path, value.as_ref(), p))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|p| (p, self.data.pointer(p).cloned()))
            .collect::<Vec<_>>();
        if value.is_none() && !keep.is_empty() {
            return Ok(None);
        }
        write(&mut self.data, path, value)?;
        for (p, old) in keep {
            if old.is_some() || self.data.pointer(p).is_some() {
                write(&mut self.data, p, old)?;
            }
        }
        if let Some(r) = &removal {
            self.rebase(r);
        }
        Ok(removal)
    }
}

fn write(root: &mut Value, path: &str, value: Option<Value>) -> Result<()> {
    ensure!(
        path.len() <= 4096 && path.matches('/').count() <= 32,
        "data path too deep"
    );
    if path.is_empty() {
        *root = value.unwrap_or_else(|| json!({}));
        ensure!(root.is_object(), "surface data root must be an object");
        return Ok(());
    }
    let path = path
        .strip_prefix('/')
        .context("expected absolute JSON Pointer")?;
    let mut parts = path.split('/').peekable();
    let mut target = root;
    while let Some(token) = parts.next() {
        let key = token.replace("~1", "/").replace("~0", "~");
        let last = parts.peek().is_none();
        if target.is_null() {
            if value.is_none() {
                return Ok(());
            }
            *target = json!({});
        }
        if target.is_array() {
            let array = target.as_array_mut().context("expected array")?;
            let i = if key == "-" && last && value.is_some() {
                array.len()
            } else {
                ensure!(
                    key == "0" || !key.starts_with(['0', '+']),
                    "invalid array index"
                );
                key.parse::<usize>()?
            };
            ensure!(
                i < array.len() || i == array.len() && value.is_some(),
                "array index out of range"
            );
            if i == array.len() {
                array.push(Value::Null);
            }
            if last {
                if let Some(v) = value {
                    array[i] = v;
                } else {
                    array.remove(i);
                }
                return Ok(());
            }
            target = &mut array[i];
        } else {
            let object = target.as_object_mut().context("path traverses a scalar")?;
            if last {
                if let Some(v) = value {
                    object.insert(key, v);
                } else {
                    object.remove(&key);
                }
                return Ok(());
            }
            if value.is_none() && !object.contains_key(&key) {
                return Ok(());
            }
            target = object.entry(key).or_insert(Value::Null);
        }
    }
    Ok(())
}
