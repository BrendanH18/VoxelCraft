//! Resolve pack-owned holder sets against the candidate selection, before
//! publishing a level. The guest receives ordinary block ids and can load
//! the snapshot without the server's tag files or a global registry swap.
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{bare, known_block};
use crate::datapack::{DataPacks, TagValue, active::builtin_tag, files};
use crate::world::custom_dimension::MAX_TEXT;

const FOLDER: &str = "tags/block";
const MAX_DEPTH: usize = 32;

pub(crate) struct BlockTags<'a> {
    packs: &'a DataPacks,
    has_files: OnceCell<bool>,
    merged: OnceCell<BTreeMap<String, Vec<TagValue>>>,
}

impl<'a> BlockTags<'a> {
    pub(crate) fn new(packs: &'a DataPacks) -> Self {
        Self { packs, has_files: OnceCell::new(), merged: OnceCell::new() }
    }

    pub(crate) fn resolve_infiniburn(&self, rules: &mut Value) -> Result<(), String> {
        let Some(tag) = rules["infiniburn"].as_str().and_then(|s| s.strip_prefix('#')) else { return Ok(()) };
        let id = files::full_id(tag).ok_or_else(|| format!("infiniburn: invalid block tag #{tag}"))?;
        if !*self.has_files.get_or_init(|| !self.packs.ids(FOLDER).is_empty()) {
            return Ok(());
        }
        // A vanilla tag may itself include a pack-modified tag. Walk the
        // selected layers before deciding whether this reference can travel
        // unchanged. Unknown root ids are rejected by Infiniburn::parse.
        if self.packs.file(FOLDER, &id).is_none() && !self.merged().contains_key(&id) {
            return Ok(());
        }
        let mut result = Expansion::default();
        self.visit(&id, true, &mut result).map_err(|e| format!("infiniburn #{id}: {e}"))?;
        if !result.changed {
            return Ok(());
        }
        rules["infiniburn"] = Value::Array(result.blocks.into_iter().map(Value::String).collect());
        if rules.to_string().len() > MAX_TEXT {
            return Err(format!("infiniburn #{id}: expanded dimension type exceeds {MAX_TEXT} bytes"));
        }
        Ok(())
    }

    fn merged(&self) -> &BTreeMap<String, Vec<TagValue>> {
        self.merged.get_or_init(|| self.packs.tags(FOLDER))
    }

    fn visit(&self, id: &str, required: bool, out: &mut Expansion) -> Result<(), String> {
        if out.complete.contains(id) {
            return Ok(());
        }
        if out.path.iter().any(|active| active == id) {
            return Err(format!("recursive block tag #{} -> #{id}", out.path.join(" -> #")));
        }
        if out.path.len() >= MAX_DEPTH {
            return Err(format!("block tag #{id} nesting exceeds {MAX_DEPTH}"));
        }
        if let Some(bytes) = self.packs.file(FOLDER, id) {
            out.changed = true;
            if bytes.len() > MAX_TEXT {
                return Err(format!("block tag #{id} exceeds {MAX_TEXT} bytes"));
            }
            // DataPacks::tags follows TagLoader's rule of skipping malformed
            // files. Do not silently use a lower layer for an explicit rule.
            files::parse_tag_file(bytes).map_err(|e| format!("invalid block tag #{id}: {e}"))?;
        }
        if let Some(values) = self.merged().get(id) {
            // Count each edge once even for heavily shared subgraphs.
            out.entries += values.len();
            if out.entries > MAX_TEXT {
                return Err(format!("block tag #{id} expands through more than {MAX_TEXT} entries"));
            }
            out.path.push(id.to_owned());
            for value in values {
                if let Some(inner) = value.id.strip_prefix('#') {
                    self.visit(inner, value.required, out)?;
                } else if known_block(bare(&value.id)) {
                    out.blocks.insert(value.id.clone());
                } else if value.required {
                    return Err(format!("block tag #{id} requires unknown block {}", value.id));
                }
            }
            out.path.pop();
        } else if let Some(blocks) = builtin_tag("block", id) {
            // Test and mod selections can be built without a vanilla layer.
            out.blocks.extend(blocks.iter().map(|block| format!("minecraft:{block}")));
        } else if required {
            return Err(format!("missing required block tag #{id}"));
        } else {
            // A later reference can still require this tag.
            return Ok(());
        }
        out.complete.insert(id.to_owned());
        Ok(())
    }
}

#[derive(Default)]
struct Expansion {
    path: Vec<String>,
    complete: BTreeSet<String>,
    blocks: BTreeSet<String>,
    entries: usize,
    changed: bool,
}
