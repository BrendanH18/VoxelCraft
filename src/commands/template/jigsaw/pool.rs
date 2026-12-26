//! A per-invocation view of the selected template pools. Weights repeat
//! references, never templates. Only elements the search tries are decoded.

use std::cell::OnceCell;
use std::collections::HashMap;

use serde_json::Value;

use super::*;
use crate::datapack::bare;
use crate::world::jigsaw::rules;
use crate::world::jigsaw_block::identifier;
use crate::world::loot::shuffle;

pub(super) const FOLDER: &str = "worldgen/template_pool";
const MAX_WEIGHT: usize = 4096;
const MAX_LAYERS: usize = 16;
const MAX_FILES: usize = 256;
const MAX_AXIS: i32 = 128;
const MAX_JSON: usize = 1024 * 1024;

type Pick = Option<Rc<Choice>>;

pub(super) struct Pool {
    pub fallback: String,
    pub choices: Vec<Pick>,
}

pub(super) struct Choice {
    layers: Vec<Layer<String>>,
    terrain: bool,
    resolved: OnceCell<Rc<Model>>,
}

pub(super) struct Library<'a, 's> {
    pub server: &'a mut Server<'s>,
    packs: Arc<DataPacks>,
    pools: HashMap<String, Option<Rc<Pool>>>,
    files: HashMap<String, Option<Arc<Stored>>>,
}

impl<'a, 's> Library<'a, 's> {
    pub fn new(server: &'a mut Server<'s>, packs: Arc<DataPacks>) -> Self {
        Self { server, packs, pools: HashMap::new(), files: HashMap::new() }
    }

    pub fn pool(&mut self, id: &str, budget: &mut Budget) -> Result<Option<Rc<Pool>>, String> {
        budget.pay(1 + id.len() as u64 / 16)?;
        if let Some(hit) = self.pools.get(id) {
            return Ok(hit.clone());
        }
        if self.pools.len() >= MAX_FILES {
            return Err(run::TOO_MUCH.into());
        }
        let pool = if let Some(bytes) = self.packs.file(FOLDER, id) {
            if bytes.len() > MAX_JSON {
                return Err(run::TOO_MUCH.into());
            }
            budget.pay(32 + bytes.len() as u64 / 4)?;
            let root = serde_json::from_slice(bytes).map_err(|_| format!("Invalid template pool \"{id}\""))?;
            Some(Pool::parse(&root).map_err(|why| format!("Template pool \"{id}\": {why}"))?)
        } else if id == jigsaw_block::EMPTY {
            Some(Pool { fallback: id.into(), choices: vec![] })
        } else {
            builtin::pool(id)
        };
        let pooled = pool.map(Rc::new);
        self.pools.insert(id.to_string(), pooled.clone());
        Ok(pooled)
    }

    fn file(&mut self, id: &str, budget: &mut Budget) -> Result<Option<Arc<Stored>>, String> {
        if let Some(hit) = self.files.get(id) {
            return Ok(hit.clone());
        }
        if self.files.len() >= MAX_FILES {
            return Err(run::TOO_MUCH.into());
        }
        budget.pay(512)?;
        let Some(stored) = self.server.lookup_structure(id) else {
            self.files.insert(id.to_string(), None);
            return Ok(None);
        };
        let t = &stored.template;
        if t.size.min_element() < 1 || t.size.max_element() > MAX_AXIS || t.palettes.is_empty() {
            return Err(FAILED.into());
        }
        // Count expanded states and data even for a candidate which can
        // never connect. It stays in this request's cache either way.
        for palette in &t.palettes {
            for info in palette {
                // A file can claim a tiny size while putting blocks far
                // outside it. Check actual positions before any arithmetic.
                if info.pos.min_element() < 0 || !info.pos.cmplt(t.size).all() {
                    return Err(FAILED.into());
                }
                let fields = &info.state.props;
                let bytes = info.state.name.len() + fields.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>();
                let data = info.nbt.as_ref().map_or(0, |tag| tag.weight());
                budget.pay(5 + fields.len() as u64 * 3 + bytes as u64 / 16 + data)?;
            }
        }
        for e in &t.entities {
            if !e.pos.is_finite()
                || e.pos.min_element() < 0.0
                || !e.pos.cmple(t.size.as_dvec3()).all()
                || (e.nbt.contains("block_pos") && (e.block_pos.min_element() < 0 || !e.block_pos.cmplt(t.size).all()))
            {
                return Err(FAILED.into());
            }
            budget.pay(10 + e.nbt.weight())?;
        }
        self.files.insert(id.to_string(), Some(Arc::clone(&stored)));
        Ok(Some(stored))
    }
}

impl Pool {
    pub fn append(&self, choices: &mut Vec<Pick>, rng: &mut JavaRandom, budget: &mut Budget) -> Result<(), String> {
        budget.pay(self.choices.len() as u64)?;
        let from = choices.len();
        choices.extend_from_slice(&self.choices);
        shuffle(&mut choices[from..], rng);
        Ok(())
    }

    fn parse(v: &Value) -> Result<Self, &'static str> {
        let fallback = v["fallback"].as_str().and_then(identifier).ok_or("invalid fallback")?;
        let mut choices = Vec::new();
        for item in v["elements"].as_array().ok_or("missing elements")? {
            let weight = item["weight"].as_u64().filter(|w| (1..=150).contains(w)).ok_or("invalid weight")? as usize;
            if choices.len() + weight > MAX_WEIGHT {
                return Err("too much weight");
            }
            let element = &item["element"];
            let choice = if element["element_type"].as_str().map(bare) == Some("empty_pool_element") {
                None
            } else {
                let mut layers = Vec::new();
                collect(element, &mut layers, 0)?;
                let terrain = match element["projection"].as_str() {
                    Some("rigid") => false,
                    Some("terrain_matching") => true,
                    _ => return Err("invalid projection"),
                };
                Some(Choice::new(layers, terrain))
            };
            choices.extend(std::iter::repeat_n(choice, weight));
        }
        Ok(Self { fallback, choices })
    }
}

fn collect(element: &Value, out: &mut Vec<Layer<String>>, depth: usize) -> Result<(), &'static str> {
    if depth >= MAX_LAYERS || out.len() >= MAX_LAYERS {
        return Err("too many element layers");
    }
    if !element["corner_constraint"].is_null() {
        return Err("unsupported corner constraint");
    }
    let legacy = match element["element_type"].as_str().map(bare) {
        Some("single_pool_element") => false,
        Some("legacy_single_pool_element") => true,
        Some("feature_pool_element") => {
            let feature = Feature::read(&element["feature"]).ok_or("unsupported pool feature")?;
            out.push(Layer::Feature(feature));
            return Ok(());
        }
        Some("empty_pool_element") => {
            out.push(Layer::Empty);
            return Ok(());
        }
        Some("list_pool_element") => {
            let list = element["elements"].as_array().filter(|a| !a.is_empty()).ok_or("empty list element")?;
            for next in list {
                collect(next, out, depth + 1)?;
            }
            return Ok(());
        }
        _ => return Err("unsupported pool element"),
    };
    let processor = match &element["processors"] {
        Value::String(id) if bare(id) == "empty" => None,
        Value::String(id) => Some(rules::list(bare(id)).ok_or("unknown processor list")?),
        Value::Array(a) if a.is_empty() => None,
        v if v["processors"].as_array().is_some_and(Vec::is_empty) => None,
        _ => return Err("unsupported processors"),
    };
    let waterlog = match element.get("override_liquid_settings") {
        None => true,
        Some(v) if v == "apply_waterlogging" => true,
        Some(v) if v == "ignore_waterlogging" => false,
        _ => return Err("invalid liquid settings"),
    };
    let location = element["location"].as_str().and_then(identifier).ok_or("invalid template location")?;
    out.push(Layer::Template(TemplateLayer { template: location, legacy, waterlog, processor }));
    Ok(())
}

impl Choice {
    fn new(layers: Vec<Layer<String>>, terrain: bool) -> Rc<Self> {
        Rc::new(Self { layers, terrain, resolved: OnceCell::new() })
    }

    pub fn builtin(entry: builtin::Entry) -> Rc<Self> {
        Self::new(vec![Layer::Builtin(entry)], entry.template().projection == crate::world::jigsaw::Projection::Terrain)
    }

    pub fn model(&self, library: &mut Library<'_, '_>, budget: &mut Budget) -> Result<Rc<Model>, String> {
        budget.pay(4)?;
        if let Some(model) = self.resolved.get() {
            return Ok(Rc::clone(model));
        }
        let model = resolve(&self.layers, self.terrain, library, budget)?;
        let model = Rc::new(model);
        let _ = self.resolved.set(Rc::clone(&model));
        Ok(model)
    }
}

fn resolve(
    specs: &[Layer<String>],
    terrain: bool,
    library: &mut Library<'_, '_>,
    budget: &mut Budget,
) -> Result<Model, String> {
    let mut layers = Vec::new();
    let mut size = IVec3::ZERO;
    let mut cost = 0;
    let mut entities = 0;
    for spec in specs {
        let original;
        let (spec, builtin) = match spec {
            Layer::Feature(feature) => {
                size = size.max(IVec3::ONE);
                // Placed features use the world's live feature interpreter.
                // Bound their count separately from the one-cell box.
                cost += 128_000;
                layers.push(Layer::Feature(*feature));
                continue;
            }
            Layer::Empty => {
                layers.push(Layer::Empty);
                continue;
            }
            Layer::Template(spec) => (spec, None),
            Layer::Builtin(entry) => {
                original = TemplateLayer {
                    template: format!("minecraft:{}", entry.template().name),
                    legacy: entry.legacy,
                    waterlog: entry.waterlog,
                    processor: entry.processor,
                };
                (&original, Some(*entry))
            }
        };
        // A generated file or pack can replace a catalogue location.
        // Synthetic feature and already joined list names have no file.
        let stored = if builtin.is_some() && identifier(&spec.template).is_none() {
            None
        } else {
            library.file(&spec.template, budget)?
        };
        let Some(stored) = stored else {
            let entry = builtin
                .or_else(|| builtin::Entry::named(spec))
                .ok_or_else(|| format!("There is no template with ID \"{}\"", spec.template))?;
            let t = entry.template();
            size = size.max(t.size);
            entities += t.mobs.len();
            cost += entry.cost();
            layers.push(Layer::Builtin(entry));
            continue;
        };
        let t = &stored.template;
        size = size.max(t.size);
        entities += t.entities.len();
        cost += t.entities.iter().map(|e| 100 + 3 * e.nbt.weight()).sum::<u64>();
        let mut most = 0;
        for palette in &t.palettes {
            budget.pay(palette.len() as u64)?;
            let nbt = palette.iter().filter_map(|b| b.nbt.as_ref()).map(|data| data.weight()).sum::<u64>();
            most = most.max(run::block_cost(palette.len() as i64) + 3 * nbt);
        }
        cost += most;
        layers.push(Layer::Template(TemplateLayer {
            template: stored,
            legacy: spec.legacy,
            waterlog: spec.waterlog,
            processor: spec.processor,
        }));
    }
    let connectors = match &layers[0] {
        Layer::Builtin(entry) => vec![entry.connectors()],
        Layer::Template(layer) => read_connectors(&layer.template, budget)?,
        Layer::Feature(_) => vec![vec![Connector {
            pos: IVec3::ZERO,
            front: IVec3::NEG_Y,
            top: IVec3::Z,
            data: Entity { name: String::new(), ..Entity::default() },
        }]],
        Layer::Empty => vec![Vec::new()],
    };
    Ok(Model { size, terrain, connectors, layers, cost, entities })
}

fn read_connectors(stored: &Stored, budget: &mut Budget) -> Result<Vec<Vec<Connector>>, String> {
    let mut connectors = Vec::new();
    for blocks in &stored.template.palettes {
        let mut joints = Vec::new();
        for info in blocks {
            if bare(&info.state.name) != "jigsaw" {
                continue;
            }
            let Some(data) = &info.nbt else { continue };
            budget.pay(16 + data.weight())?;
            let (front, top) = jigsaw_block::axes(super::super::game_block(&info.state)).ok_or(FAILED)?;
            joints.push(Connector { pos: info.pos, front, top, data: Entity::load(data, front.y != 0) });
        }
        connectors.push(joints);
    }
    Ok(connectors)
}
