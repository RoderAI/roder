use crate::{
    binding,
    model::{Model, Removal},
    wire::{self, Operation},
};
use anyhow::{Context, Result, ensure};
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// An A2UI renderer-to-agent message and optional model snapshot. The host
/// decides whether to start a turn. Rendering alone never produces an event.
#[derive(Clone, Debug)]
pub struct Action {
    pub message: Value,
    pub data_model: Option<Value>,
}

/// One set of components and their private data, isolated by surface ID.
#[derive(Clone)]
pub struct Surface {
    pub(crate) id: String,
    catalog: String,
    send_data_model: bool,
    pub(crate) components: HashMap<String, Value>,
    model: Model,
    local: HashMap<(String, String), Value>,
}

impl Surface {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn catalog(&self) -> &str {
        &self.catalog
    }
    pub fn data(&self) -> &Value {
        &self.model.data
    }
    pub fn component(&self, id: &str) -> Option<&Value> {
        self.components.get(id)
    }

    /// Resolve the props of a component in a template item, or use "" for root.
    pub fn props(&self, id: &str, scope: &str) -> Option<Value> {
        let node = self.component(id)?;
        let mut result = binding::resolve(node, self.data(), scope);
        if !result.is_object() {
            return None;
        }
        let key = (id.to_owned(), scope.to_owned());
        if let Some(local) = self.local.get(&key).and_then(Value::as_object) {
            for (name, v) in local {
                if node[name].get("@path").is_none() {
                    result[name] = v.clone()
                }
            }
        }
        Some(result)
    }

    pub(crate) fn touched(&self, id: &str, scope: &str) -> bool {
        self.local.contains_key(&(id.to_owned(), scope.to_owned()))
    }

    fn rebase(&mut self, removed: Removal<'_>) {
        self.local = std::mem::take(&mut self.local)
            .into_iter()
            .filter_map(|((id, scope), v)| Some(((id, removed.rebase(scope)?), v)))
            .collect();
    }

    pub(crate) fn set_data(&mut self, path: &str, value: Value) -> Result<()> {
        if let Some(removed) = self.model.set_data(path, value)? {
            self.rebase(removed);
        }
        Ok(())
    }

    pub(crate) fn edit(&mut self, id: &str, scope: &str, key: &str, value: Value) -> Result<()> {
        let node = self.component(id).context("missing component")?;
        let bound = node[key]["@path"]
            .as_str()
            .map(|p| binding::pointer(scope, p));
        let entry = (id.to_owned(), scope.to_owned());
        if bound.is_none() || !self.local.contains_key(&entry) {
            let mut local = self.local.get(&entry).cloned().unwrap_or_else(|| json!({}));
            if bound.is_none() {
                local[key] = value.clone();
            }
            let other = self.local.iter().filter(|(k, _)| **k != entry);
            let bytes = local_bytes(other.chain(std::iter::once((&entry, &local))))?;
            ensure!(bytes <= 1024 * 1024, "surface input too large");
            if let Some(path) = bound {
                self.model.edit(&path, value)?;
            }
            self.local.insert(entry, local);
        } else if let Some(path) = bound {
            self.model.edit(&path, value)?;
        }
        Ok(())
    }

    pub(crate) fn event(&self, source: &str, scope: &str, event: &Value) -> Result<Action> {
        let event = binding::resolve(event, self.data(), scope);
        let name = event["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("action needs a name")?;
        let mut action = json!({
            "name":name,"surfaceId": self.id,"sourceComponentId":source,
            "timestamp":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),
            "context": event.get("context").cloned().unwrap_or_else(||json!({})),
        });
        ensure!(
            action["context"].is_object(),
            "expected event context object"
        );
        if let Some(text) = event["userMessage"].as_str() {
            action["userMessage"] = json!(text);
        }
        Ok(Action {
            message: json!({"version":"1.0","action":action}),
            data_model: self.send_data_model.then(|| self.data().clone()),
        })
    }

    // A stream may refer to children before their definitions arrive. Walk
    // known edges only, and reject a later update that would close a cycle.
    fn validate(&self) -> Result<()> {
        fn visit<'a>(
            s: &'a Surface,
            id: &'a str,
            stack: &mut HashSet<&'a str>,
            depths: &mut HashMap<&'a str, usize>,
        ) -> Result<usize> {
            if let Some(d) = depths.get(id) {
                return Ok(*d);
            }
            let Some(node) = s.component(id) else {
                return Ok(0);
            };
            ensure!(stack.len() < 32, "component tree too deep");
            ensure!(stack.insert(id), "cyclic component reference at {id}");
            let mut depth = 1;
            let mut edge = |child: &'a Value| -> Result<()> {
                if let Some(next) = child.as_str() {
                    depth = depth.max(1 + visit(s, next, stack, depths)?);
                }
                Ok(())
            };
            for key in ["child", "trigger", "content"] {
                edge(&node[key])?;
            }
            edge(&node["children"]["componentId"])?;
            for child in list(&node["children"])
                .iter()
                .chain(list(&node["cellComponents"]))
            {
                edge(child)?;
            }
            for tab in list(&node["tabs"]) {
                edge(&tab["child"])?;
            }
            ensure!(depth <= 32, "component tree too deep");
            stack.remove(id);
            depths.insert(id, depth);
            Ok(depth)
        }
        let mut stack = HashSet::new();
        let mut depths = HashMap::new();
        for id in self.components.keys() {
            visit(self, id, &mut stack, &mut depths)?;
        }
        Ok(())
    }
}

fn local_bytes<'a>(
    entries: impl Iterator<Item = (&'a (String, String), &'a Value)>,
) -> Result<usize> {
    let mut bytes = 0;
    for ((id, scope), value) in entries {
        bytes += id.len() + scope.len() + serde_json::to_vec(value)?.len();
    }
    Ok(bytes)
}

pub(crate) fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// Ordered surfaces for one conversation or render target. Each call is
/// atomic, so a bad operation cannot partially replace an interactive form.
#[derive(Default, Clone)]
pub struct Document {
    pub(crate) surfaces: Vec<Surface>,
}

impl Document {
    pub fn surfaces(&self) -> &[Surface] {
        &self.surfaces
    }
    pub fn surface(&self, id: &str) -> Option<&Surface> {
        self.surfaces.iter().find(|s| s.id == id)
    }
    pub(crate) fn surface_mut(&mut self, id: &str) -> Result<&mut Surface> {
        self.surfaces
            .iter_mut()
            .find(|s| s.id == id)
            .with_context(|| format!("unknown surface {id}"))
    }
    /// Decode a single JSON operation, an envelope, or a sequence of JSON
    /// operations separated by whitespace (including CopilotKit markdown).
    pub fn from_json(text: &str) -> Result<Self> {
        let mut doc = Self::default();
        ensure!(
            doc.append_json(text, false)? > 0,
            "no complete A2UI operations"
        );
        Ok(doc)
    }

    /// Append complete JSON frames. If streaming, leave an unfinished final
    /// frame for the caller. Returns the consumed byte count. On failure no
    /// operations are committed.
    pub fn append_json(&mut self, text: &str, streaming: bool) -> Result<usize> {
        ensure!(text.len() <= 2 * 1024 * 1024, "A2UI block too large");
        let mut doc = self.clone();
        let mut count = 0;
        let mut consumed = 0;
        let mut stream = serde_json::Deserializer::from_str(text).into_iter::<Value>();
        while let Some(frame) = stream.next() {
            let frame = match frame {
                Err(e) if streaming && e.is_eof() => break,
                result => result?,
            };
            for op in wire::decode(&frame)? {
                count += 1;
                ensure!(count <= 1024, "too many operations");
                doc.update(op)?;
            }
            consumed = stream.byte_offset();
        }
        if consumed > 0 {
            doc.validate()?;
            *self = doc;
        }
        Ok(consumed)
    }

    /// Apply a complete message or batch, retaining edits to bound values.
    pub fn apply(&mut self, input: &Value) -> Result<()> {
        let ops = wire::decode(input)?;
        ensure!(ops.len() <= 1024, "too many operations");
        let mut next = self.clone();
        for op in ops {
            next.update(op)?;
        }
        next.validate()?;
        *self = next;
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        let mut bytes = 0;
        for s in &self.surfaces {
            let size = serde_json::to_vec(s.data())?.len();
            ensure!(size <= 1024 * 1024, "surface data too large");
            bytes += serde_json::to_vec(&s.components)?.len() + size + local_bytes(s.local.iter())?;
            ensure!(bytes <= 4 * 1024 * 1024, "surface budget exceeded");
            s.validate()?;
        }
        Ok(())
    }

    fn update(&mut self, op: Operation) -> Result<()> {
        match op {
            Operation::Create {
                id,
                catalog,
                send_data_model,
            } => {
                ensure!(self.surfaces.len() < 32, "too many surfaces");
                ensure!(self.surface(&id).is_none(), "duplicate surface {id}");
                self.surfaces.push(Surface {
                    id,
                    catalog,
                    send_data_model,
                    components: HashMap::new(),
                    model: Model::default(),
                    local: HashMap::new(),
                });
            }
            Operation::Delete { id } => {
                let index = self
                    .surfaces
                    .iter()
                    .position(|s| s.id == id)
                    .context("cannot delete unknown surface")?;
                self.surfaces.remove(index);
            }
            Operation::Components { id, components } => {
                let surface = self.surface_mut(&id)?;
                for node in components {
                    let key = node["id"].as_str().context("missing component id")?;
                    let kind = node["component"]
                        .as_str()
                        .context("missing component kind")?;
                    ensure!(
                        crate::render::supported(kind),
                        "unsupported component {kind}"
                    );
                    if kind == "Button" && node.get("action").is_some() {
                        let catalog = node["catalogId"]
                            .as_str()
                            .or_else(|| node["@catalogId"].as_str())
                            .unwrap_or(surface.catalog());
                        ensure!(
                            catalog == wire::BASIC_CATALOG && node.get("onClick").is_none(),
                            "standardUI buttons use onClick"
                        );
                    }
                    if let Some(prev) = surface.components.get(key) {
                        surface.local.retain(|(k, _), state| {
                            if k != key {
                                return true;
                            }
                            if prev["component"] != kind {
                                return false;
                            }
                            if let Some(local) = state.as_object_mut() {
                                local.retain(|name, _| {
                                    node[name].get("@path").is_none()
                                        && (node.get(name).is_some() || prev.get(name).is_none())
                                });
                            }
                            true
                        });
                    }
                    surface.components.insert(key.to_owned(), node);
                    ensure!(surface.components.len() <= 2048, "too many components");
                }
            }
            Operation::Data { id, path, value } => {
                let s = self.surface_mut(&id)?;
                if let Some(removed) = s.model.patch(&path, value)? {
                    s.rebase(removed);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
