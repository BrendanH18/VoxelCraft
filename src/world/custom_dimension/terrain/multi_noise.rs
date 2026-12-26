//! Java 26.4.1 Climate.ParameterList. Quantize endpoints as well as
//! samples once, then compare integer squared distances. The seventh
//! coordinate is the entry's offset, measured against zero.

use serde_json::Value;

use super::{Biome, keys};

const AXES: [&str; 7] = ["temperature", "humidity", "continentalness", "erosion", "depth", "weirdness", "offset"];
const FANOUT: usize = 19;

#[derive(Debug, PartialEq)]
pub(super) struct Parameters {
    biomes: Box<[Biome]>,
    index: Node,
}

#[derive(Debug, Copy, Clone, PartialEq)]
struct Span {
    min: i32,
    max: i32,
}

type Bounds = [Span; 7];

#[derive(Clone, Copy)]
struct Entry {
    bounds: Bounds,
    biome: Biome,
}

fn quantize(x: f32) -> i32 {
    (x * 10_000.0) as i32
}

impl Span {
    fn parse(v: &Value) -> Result<Self, String> {
        let endpoint = |v: &Value| {
            v.as_f64().map(|x| x as f32).filter(|x| (-2.0..=2.0).contains(x)).ok_or("expected a number in -2..=2")
        };
        let (min, max) = match v {
            Value::Array(pair) if pair.len() == 2 => (endpoint(&pair[0])?, endpoint(&pair[1])?),
            Value::Object(_) => {
                keys(v, &["min", "max"])?;
                (endpoint(&v["min"])?, endpoint(&v["max"])?)
            }
            Value::Number(_) => (endpoint(v)?, endpoint(v)?),
            _ => return Err("expected a number, [min,max] or {min,max}".into()),
        };
        if min.total_cmp(&max).is_gt() {
            return Err("min is greater than max".into());
        }
        Ok(Self { min: quantize(min), max: quantize(max) })
    }

    fn overlaps(self, other: Self) -> bool {
        self == other || self.min.max(other.min) < self.max.min(other.max)
    }

    fn centre(self) -> i32 {
        (self.min + self.max) / 2
    }

    /// The upper edge is exclusive in 26.4.1, even for point ranges.
    fn distance(self, target: i32) -> i64 {
        i64::from((target - self.max + 1).max(self.min - target).max(0))
    }
}

impl Entry {
    fn parse(v: &Value, read_biome: &impl Fn(&Value) -> Result<Biome, String>) -> Result<Self, String> {
        keys(v, &["biome", "parameters"])?;
        let biome = read_biome(&v["biome"])?;
        let p = &v["parameters"];
        keys(p, &AXES).map_err(|e| format!("parameters: {e}"))?;
        let offset = p["offset"]
            .as_f64()
            .map(|x| x as f32)
            .filter(|x| (0.0..=1.0).contains(x))
            .ok_or("parameters.offset must be a number in 0..=1")?;
        let mut bounds = [Span { min: quantize(offset), max: quantize(offset) }; 7];
        for (span, axis) in bounds[..6].iter_mut().zip(AXES) {
            *span = Span::parse(&p[axis]).map_err(|e| format!("parameters.{axis}: {e}"))?;
        }
        Ok(Self { bounds, biome })
    }

    fn conflicts(self, other: &Self) -> bool {
        self.biome != other.biome && self.bounds.into_iter().zip(other.bounds).all(|(a, b)| a.overlaps(b))
    }
}

impl Parameters {
    pub(super) fn parse(v: &Value, read_biome: impl Fn(&Value) -> Result<Biome, String>) -> Result<Self, String> {
        let list =
            v.as_array().filter(|a| !a.is_empty()).ok_or("biomes must be a nonempty list of parameter entries")?;
        let mut entries = Vec::with_capacity(list.len());
        let mut biomes = Vec::new();
        for (i, value) in list.iter().enumerate() {
            let entry = Entry::parse(value, &read_biome).map_err(|e| format!("biomes[{i}]: {e}"))?;
            if let Some(j) = entries.iter().position(|other| entry.conflicts(other)) {
                return Err(format!("biomes[{j}] and biomes[{i}] overlap on all climate axes with equal offsets"));
            }
            if !biomes.contains(&entry.biome) {
                biomes.push(entry.biome);
            }
            entries.push(entry);
        }
        Ok(Self { biomes: biomes.into_boxed_slice(), index: Node::build(&mut entries) })
    }

    pub(super) fn biomes(&self) -> &[Biome] {
        &self.biomes
    }

    pub(super) fn find(&self, sample: [f32; 6]) -> Biome {
        let mut target = [0; 7];
        target[..6].copy_from_slice(&sample.map(quantize));
        let mut best = (i64::MAX, self.biomes[0]);
        self.index.search(&target, &mut best);
        best.1
    }
}

/// Keep the same search order as a fresh Java R-tree. On an exact tie
/// always keep its first match. Reusing a thread's last winner would let
/// worker scheduling and the order in which chunks load alter the land.
#[derive(Debug, PartialEq)]
struct Node {
    bounds: Bounds,
    contents: Contents,
}

#[derive(Debug, PartialEq)]
enum Contents {
    Leaf(Biome),
    Children(Box<[Node]>),
}

fn bounds(entries: &[Entry]) -> Bounds {
    let mut out = entries[0].bounds;
    for e in &entries[1..] {
        for (span, b) in out.iter_mut().zip(e.bounds) {
            span.min = span.min.min(b.min);
            span.max = span.max.max(b.max);
        }
    }
    out
}

fn order(spans: Bounds, axis: usize) -> [i32; 7] {
    let mut centres = spans.map(Span::centre);
    centres.rotate_left(axis);
    centres
}

impl Node {
    fn build(entries: &mut [Entry]) -> Self {
        let contents = if entries.len() == 1 {
            Contents::Leaf(entries[0].biome)
        } else if entries.len() <= FANOUT {
            entries.sort_by_key(|e| e.bounds.iter().map(|b| b.centre().abs()).sum::<i32>());
            Contents::Children(
                entries.iter().map(|e| Node { bounds: e.bounds, contents: Contents::Leaf(e.biome) }).collect(),
            )
        } else {
            // Bucket along the axis with the tightest combined bounds.
            let mut size = FANOUT;
            while size * FANOUT < entries.len() {
                size *= FANOUT;
            }
            let axis = (0..7)
                .min_by_key(|&axis| {
                    entries.sort_by_key(|e| order(e.bounds, axis));
                    entries.chunks(size).flat_map(bounds).map(|b| b.max - b.min).sum::<i32>()
                })
                .expect("seven axes");
            entries.sort_by_key(|e| order(e.bounds, axis));
            let mut groups: Vec<_> = entries.chunks_mut(size).map(Self::build).collect();
            groups.sort_by_key(|g| order(g.bounds, axis).map(i32::abs));
            Contents::Children(groups.into_boxed_slice())
        };
        Self { bounds: bounds(entries), contents }
    }

    fn search(&self, target: &[i32; 7], best: &mut (i64, Biome)) {
        let mut score = 0;
        for (span, &t) in self.bounds.iter().zip(target) {
            let distance = span.distance(t);
            score += distance * distance;
            if score >= best.0 {
                return;
            }
        }
        match &self.contents {
            Contents::Leaf(b) => *best = (score, *b),
            Contents::Children(nodes) => {
                for node in nodes {
                    node.search(target, best);
                }
            }
        }
    }
}
