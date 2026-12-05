//! v1.5 Track 3: `NbtPathArgument`, the paths `/data`, `/execute store`
//! and `/execute if data` take (`Pos[0]`, `Inventory[{Slot:0b}].count`,
//! `{Tags:["a"]}`, `list[]`).
//!
//! A path picks tags breadth first, node by node, as Java's does. An
//! element of a byte, int or long array is a new tag, so changing it
//! changes nothing. Callers work on a copy of the data and keep it only
//! when the whole operation succeeded, which is what Java's throwing out
//! of a half-changed copy amounts to.

use super::reader::{Parse, Reader};
use crate::nbt::{self, Compound, MAX_DEPTH, Tag};

pub const TOO_DEEP: &str = "Resulting NBT too deeply nested";

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// `name`.
    Child(String),
    /// `name{pattern}`.
    MatchObject(String, Compound),
    /// `{pattern}` as the first node.
    MatchRoot(Compound),
    /// `[]`.
    All,
    /// `[n]`, negative from the end.
    Index(i32),
    /// `[{pattern}]`.
    MatchElement(Compound),
}

impl Node {
    /// `createPreferredParentTag`.
    fn parent(&self) -> Tag {
        match self {
            Node::Child(_) | Node::MatchObject(..) | Node::MatchRoot(_) => Tag::Compound(Compound::new()),
            Node::All | Node::Index(_) | Node::MatchElement(_) => Tag::List(Vec::new()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NbtPath {
    /// The path as typed.
    pub text: String,
    /// Each node, and where in `text` it ends.
    pub nodes: Vec<(Node, usize)>,
}

/// A tag a path reached: one in the data, or a copy of an array element.
enum Slot<'t> {
    Ref(&'t mut Tag),
    Temp(Tag),
}

impl Slot<'_> {
    fn tag(&mut self) -> &mut Tag {
        match self {
            Slot::Ref(t) => t,
            Slot::Temp(t) => t,
        }
    }

    fn into_tag(self) -> Tag {
        match self {
            Slot::Ref(t) => t.clone(),
            Slot::Temp(t) => t,
        }
    }
}

/// `NbtPathArgument.isAllowedInUnquotedName`.
fn name_char(c: char) -> bool {
    !matches!(c, ' ' | '"' | '\'' | '[' | ']' | '.' | '{' | '}')
}

/// A compound argument (`CompoundTagArgument`, the patterns in paths).
pub fn compound(r: &mut Reader) -> Parse<Compound> {
    match nbt::parse_compound_prefix(r.rest()) {
        Ok((c, end)) => {
            r.at += end;
            Ok(c)
        }
        Err(e) => r.error_at(r.at + e.at, e.message),
    }
}

/// Any SNBT value (`NbtTagArgument`).
pub fn value(r: &mut Reader) -> Parse<Tag> {
    match nbt::parse_prefix(r.rest()) {
        Ok((t, end)) => {
            r.at += end;
            Ok(t)
        }
        Err(e) => r.error_at(r.at + e.at, e.message),
    }
}

impl NbtPath {
    /// `NbtPathArgument.parse`.
    pub fn parse(r: &mut Reader) -> Parse<Self> {
        let start = r.at;
        let mut nodes = Vec::new();
        while r.peek().is_some_and(|c| c != ' ') {
            let node = Self::node(r, nodes.is_empty())?;
            nodes.push((node, r.at - start));
            if let Some(next) = r.peek()
                && !matches!(next, ' ' | '[' | '{')
                && !r.eat('.')
            {
                return r.error("Expected '.'");
            }
        }
        if nodes.is_empty() {
            return if r.done() { r.incomplete() } else { r.error("Invalid NBT path element") };
        }
        Ok(Self { text: r.text[start..r.at].to_string(), nodes })
    }

    fn node(r: &mut Reader, first: bool) -> Parse<Node> {
        match r.peek() {
            Some('"' | '\'') => {
                let name = r.string()?;
                Self::object(r, name)
            }
            Some('[') => {
                r.skip();
                let node = match r.peek() {
                    Some('{') => Node::MatchElement(compound(r)?),
                    Some(']') => {
                        r.skip();
                        return Ok(Node::All);
                    }
                    _ => Node::Index(r.int(i32::MIN, i32::MAX)?),
                };
                if !r.eat(']') {
                    return r.error("Expected ']'");
                }
                Ok(node)
            }
            Some('{') => {
                if !first {
                    return r.error("Invalid NBT path element");
                }
                Ok(Node::MatchRoot(compound(r)?))
            }
            _ => {
                let rest = r.rest();
                let end = rest.find(|c| !name_char(c)).unwrap_or(rest.len());
                r.at += end;
                Self::object(r, rest[..end].to_string())
            }
        }
    }

    /// `readObjectNode`.
    fn object(r: &mut Reader, name: String) -> Parse<Node> {
        if name.is_empty() {
            return r.error("Invalid NBT path element");
        }
        if r.peek() == Some('{') {
            return Ok(Node::MatchObject(name, compound(r)?));
        }
        Ok(Node::Child(name))
    }

    /// `createNotFoundException`. Java looks the node's end up in a hash
    /// map, so every `[]` (one shared node) names the last one's end.
    fn not_found(&self, i: usize) -> String {
        let node = &self.nodes[i].0;
        let end = if *node == Node::All {
            self.nodes.iter().rev().find(|(n, _)| *n == Node::All).map_or(self.nodes[i].1, |(_, e)| *e)
        } else {
            self.nodes[i].1
        };
        format!("Found no elements matching {}", &self.text[..end])
    }

    /// `NbtPath.get`: copies of every tag the path reaches.
    pub fn get(&self, root: &Tag) -> Result<Vec<Tag>, String> {
        let mut found = vec![Found::Ref(root)];
        for (i, (node, _)) in self.nodes.iter().enumerate() {
            found = found.into_iter().flat_map(|t| read(node, t)).collect();
            if found.is_empty() {
                return Err(self.not_found(i));
            }
        }
        Ok(found.into_iter().map(Found::into_tag).collect())
    }

    /// `NbtPath.countMatching`.
    pub fn count(&self, root: &Tag) -> usize {
        let mut found = vec![Found::Ref(root)];
        for (node, _) in &self.nodes {
            found = found.into_iter().flat_map(|t| read(node, t)).collect();
            if found.is_empty() {
                return 0;
            }
        }
        found.len()
    }

    /// `getOrCreateParents`: the tags the last node works on, made where
    /// they are missing.
    fn parents<'t>(&self, root: &'t mut Tag) -> Result<Vec<Slot<'t>>, String> {
        let mut found = vec![Slot::Ref(root)];
        for i in 0..self.nodes.len() - 1 {
            let next = &self.nodes[i + 1].0;
            found = walk(&self.nodes[i].0, found, Some(&|| next.parent()));
            if found.is_empty() {
                return Err(self.not_found(i));
            }
        }
        Ok(found)
    }

    /// `NbtPath.getOrCreate`.
    fn get_or_create<'t>(&self, root: &'t mut Tag, new: &dyn Fn() -> Tag) -> Result<Vec<Slot<'t>>, String> {
        if self.nodes.len() >= MAX_DEPTH {
            // Java would nest the data this deep; nothing could save it.
            return Err(TOO_DEEP.into());
        }
        let parents = self.parents(root)?;
        let last = &self.nodes[self.nodes.len() - 1].0;
        Ok(walk(last, parents, Some(new)))
    }

    /// `NbtPath.set`: how many tags changed.
    pub fn set(&self, root: &mut Tag, value: &Tag) -> Result<usize, String> {
        if value.too_deep(self.nodes.len()) {
            return Err(TOO_DEEP.into());
        }
        let parents = self.parents(root)?;
        let last = &self.nodes[self.nodes.len() - 1].0;
        Ok(parents.into_iter().map(|mut p| set_tag(last, p.tag(), value)).sum())
    }

    /// `NbtPath.insert`: how many lists took the values.
    pub fn insert(&self, index: i32, root: &mut Tag, values: &[Tag]) -> Result<usize, String> {
        if values.iter().any(|v| v.too_deep(self.nodes.len())) {
            return Err(TOO_DEEP.into());
        }
        let targets = self.get_or_create(root, &|| Tag::List(Vec::new()))?;
        let mut modified = 0;
        for mut target in targets {
            let list = target.tag();
            let Some(len) = list.collection_len() else {
                return Err(format!("Expected a list: got {}", list.to_snbt()));
            };
            let mut at = if index < 0 { len as i64 + i64::from(index) + 1 } else { i64::from(index) };
            let mut changed = false;
            for v in values {
                match list.collection_insert(at, v.clone()) {
                    Some(true) => {
                        at += 1;
                        changed = true;
                    }
                    Some(false) => {}
                    None => return Err(format!("Invalid list index: {at}")),
                }
            }
            modified += usize::from(changed);
        }
        Ok(modified)
    }

    /// The compounds `/data modify … merge` merges into, made where they
    /// are missing; anything else there is an error.
    pub fn merge(&self, root: &mut Tag, with: &Compound) -> Result<usize, String> {
        let targets = self.get_or_create(root, &|| Tag::Compound(Compound::new()))?;
        let mut changed = 0;
        for mut target in targets {
            let Tag::Compound(c) = target.tag() else {
                return Err(format!("Expected an object: got {}", target.tag().to_snbt()));
            };
            let before = c.clone();
            c.merge(with);
            changed += usize::from(*c != before);
        }
        Ok(changed)
    }

    /// `NbtPath.remove`: how many tags went.
    pub fn remove(&self, root: &mut Tag) -> usize {
        let mut found = vec![Slot::Ref(root)];
        for (node, _) in &self.nodes[..self.nodes.len() - 1] {
            found = walk(node, found, None);
        }
        let last = &self.nodes[self.nodes.len() - 1].0;
        found.into_iter().map(|mut p| remove_tag(last, p.tag())).sum()
    }
}

/// A tag a read reached.
enum Found<'t> {
    Ref(&'t Tag),
    Temp(Tag),
}

impl Found<'_> {
    fn into_tag(self) -> Tag {
        match self {
            Found::Ref(t) => t.clone(),
            Found::Temp(t) => t,
        }
    }
}

/// `Node.getTag`.
fn read<'t>(node: &Node, parent: Found<'t>) -> Vec<Found<'t>> {
    let parent = match parent {
        Found::Ref(t) => t,
        // A copied array element is a number: no node finds anything in it.
        Found::Temp(_) => return Vec::new(),
    };
    match (node, parent) {
        (Node::Child(name), Tag::Compound(c)) => c.get(name).map(Found::Ref).into_iter().collect(),
        (Node::MatchObject(name, pattern), Tag::Compound(c)) => {
            let child = c.get(name);
            if nbt::matches(&Tag::Compound(pattern.clone()), child) {
                child.map(Found::Ref).into_iter().collect()
            } else {
                Vec::new()
            }
        }
        (Node::MatchRoot(pattern), t @ Tag::Compound(_)) => {
            if nbt::matches(&Tag::Compound(pattern.clone()), Some(t)) {
                vec![Found::Ref(t)]
            } else {
                Vec::new()
            }
        }
        (Node::All, Tag::List(l)) => l.iter().map(Found::Ref).collect(),
        (Node::All, t) => {
            (0..t.collection_len().unwrap_or(0)).filter_map(|i| t.collection_get(i)).map(Found::Temp).collect()
        }
        (Node::Index(i), Tag::List(l)) => index(*i, l.len()).map(|i| Found::Ref(&l[i])).into_iter().collect(),
        (Node::Index(i), t) => {
            let found = t.collection_len().and_then(|len| index(*i, len)).and_then(|i| t.collection_get(i));
            found.map(Found::Temp).into_iter().collect()
        }
        (Node::MatchElement(pattern), Tag::List(l)) => {
            let pattern = Tag::Compound(pattern.clone());
            l.iter().filter(|t| nbt::matches(&pattern, Some(t))).map(Found::Ref).collect()
        }
        _ => Vec::new(),
    }
}

/// `IndexedElementNode`'s index: negative from the end.
fn index(i: i32, len: usize) -> Option<usize> {
    let at = if i < 0 { len as i64 + i64::from(i) } else { i64::from(i) };
    (0..len as i64).contains(&at).then_some(at as usize)
}

/// `Node.getOrCreateTag` (`create` is the supplier) or `Node.getTag`, on
/// each parent in turn.
fn walk<'t>(node: &Node, parents: Vec<Slot<'t>>, create: Option<&dyn Fn() -> Tag>) -> Vec<Slot<'t>> {
    let mut out = Vec::new();
    for parent in parents {
        match parent {
            Slot::Ref(tag) => step(node, tag, create, &mut out),
            Slot::Temp(mut tag) => {
                let mut copies = Vec::new();
                step(node, &mut tag, create, &mut copies);
                out.extend(copies.into_iter().map(|s| Slot::Temp(s.into_tag())));
            }
        }
    }
    out
}

fn step<'t>(node: &Node, parent: &'t mut Tag, create: Option<&dyn Fn() -> Tag>, out: &mut Vec<Slot<'t>>) {
    match node {
        Node::Child(name) => {
            if let Tag::Compound(c) = parent {
                if let Some(new) = create
                    && !c.contains(name)
                {
                    c.put(name.clone(), new());
                }
                out.extend(c.get_mut(name).map(Slot::Ref));
            }
        }
        Node::MatchObject(name, pattern) => {
            if let Tag::Compound(c) = parent {
                if create.is_some() && !c.contains(name) {
                    c.put(name.clone(), Tag::Compound(pattern.clone()));
                    out.extend(c.get_mut(name).map(Slot::Ref));
                    return;
                }
                let pattern = Tag::Compound(pattern.clone());
                if nbt::matches(&pattern, c.get(name)) {
                    out.extend(c.get_mut(name).map(Slot::Ref));
                }
            }
        }
        Node::MatchRoot(pattern) => {
            if matches!(parent, Tag::Compound(_)) && nbt::matches(&Tag::Compound(pattern.clone()), Some(parent)) {
                out.push(Slot::Ref(parent));
            }
        }
        Node::All => {
            if let Some(new) = create
                && parent.collection_len() == Some(0)
                && parent.collection_insert(0, new()) != Some(true)
            {
                return;
            }
            match parent {
                Tag::List(l) => out.extend(l.iter_mut().map(Slot::Ref)),
                t => {
                    let n = t.collection_len().unwrap_or(0);
                    out.extend((0..n).filter_map(|i| t.collection_get(i)).map(Slot::Temp));
                }
            }
        }
        Node::Index(i) => match parent {
            Tag::List(l) => {
                if let Some(i) = index(*i, l.len()) {
                    out.push(Slot::Ref(&mut l[i]));
                }
            }
            t => {
                let found = t.collection_len().and_then(|len| index(*i, len)).and_then(|i| t.collection_get(i));
                out.extend(found.map(Slot::Temp));
            }
        },
        Node::MatchElement(pattern) => {
            if let Tag::List(l) = parent {
                let pattern_tag = Tag::Compound(pattern.clone());
                if create.is_some() && !l.iter().any(|t| nbt::matches(&pattern_tag, Some(t))) {
                    l.push(Tag::Compound(pattern.clone()));
                    out.extend(l.last_mut().map(Slot::Ref));
                    return;
                }
                out.extend(l.iter_mut().filter(|t| nbt::matches(&pattern_tag, Some(t))).map(Slot::Ref));
            }
        }
    }
}

/// `Node.setTag`.
fn set_tag(node: &Node, parent: &mut Tag, value: &Tag) -> usize {
    match node {
        Node::Child(name) => match parent {
            Tag::Compound(c) => usize::from(c.put(name.clone(), value.clone()).as_ref() != Some(value)),
            _ => 0,
        },
        Node::MatchObject(name, pattern) => match parent {
            Tag::Compound(c) => {
                let current = c.get(name);
                if nbt::matches(&Tag::Compound(pattern.clone()), current) && current != Some(value) {
                    c.put(name.clone(), value.clone());
                    1
                } else {
                    0
                }
            }
            _ => 0,
        },
        Node::MatchRoot(_) => 0,
        Node::All => {
            let Some(size) = parent.collection_len() else { return 0 };
            if size == 0 {
                return usize::from(parent.collection_insert(0, value.clone()) == Some(true));
            }
            let same = (0..size).filter(|&i| parent.collection_get(i).as_ref() == Some(value)).count();
            let changed = size - same;
            if changed == 0 {
                return 0;
            }
            parent.collection_clear();
            if parent.collection_insert(0, value.clone()) != Some(true) {
                return 0;
            }
            for i in 1..size {
                let _ = parent.collection_insert(i as i64, value.clone());
            }
            changed
        }
        Node::Index(i) => {
            let Some(at) = parent.collection_len().and_then(|len| index(*i, len)) else { return 0 };
            let changed = parent.collection_get(at).as_ref() != Some(value);
            usize::from(changed && parent.collection_set(at, value.clone()))
        }
        Node::MatchElement(pattern) => match parent {
            Tag::List(l) if l.is_empty() => {
                l.push(value.clone());
                1
            }
            Tag::List(l) => {
                let pattern = Tag::Compound(pattern.clone());
                let mut changed = 0;
                for t in l.iter_mut() {
                    if nbt::matches(&pattern, Some(t)) && t != value {
                        *t = value.clone();
                        changed += 1;
                    }
                }
                changed
            }
            _ => 0,
        },
    }
}

/// `Node.removeTag`.
fn remove_tag(node: &Node, parent: &mut Tag) -> usize {
    match node {
        Node::Child(name) => match parent {
            Tag::Compound(c) => usize::from(c.remove(name).is_some()),
            _ => 0,
        },
        Node::MatchObject(name, pattern) => match parent {
            Tag::Compound(c) if nbt::matches(&Tag::Compound(pattern.clone()), c.get(name)) => {
                c.remove(name);
                1
            }
            _ => 0,
        },
        Node::MatchRoot(_) => 0,
        Node::All => {
            let size = parent.collection_len().unwrap_or(0);
            parent.collection_clear();
            size
        }
        Node::Index(i) => match parent.collection_len().and_then(|len| index(*i, len)) {
            Some(at) => {
                parent.collection_remove(at);
                1
            }
            None => 0,
        },
        Node::MatchElement(pattern) => match parent {
            Tag::List(l) => {
                let pattern = Tag::Compound(pattern.clone());
                let before = l.len();
                l.retain(|t| !nbt::matches(&pattern, Some(t)));
                before - l.len()
            }
            _ => 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> NbtPath {
        NbtPath::parse(&mut Reader::new(text, &[])).unwrap_or_else(|e| panic!("{text}: {e:?}"))
    }

    fn tag(text: &str) -> Tag {
        nbt::parse(text).unwrap()
    }

    #[test]
    fn paths_parse_as_java_parses_them() {
        let p = path("a.\"b c\"[0][].d{x:1b}[{y:2}]");
        assert_eq!(p.nodes.len(), 6);
        assert_eq!(p.nodes[1].0, Node::Child("b c".into()));
        assert_eq!(p.nodes[2].0, Node::Index(0));
        assert_eq!(p.nodes[3].0, Node::All);
        assert!(matches!(p.nodes[4].0, Node::MatchObject(ref n, _) if n == "d"));
        assert!(matches!(p.nodes[5].0, Node::MatchElement(_)));
        assert!(matches!(path("{a:1}.b").nodes[0].0, Node::MatchRoot(_)));
        let err = |text: &str| NbtPath::parse(&mut Reader::new(text, &[])).unwrap_err().message;
        assert_eq!(err("a.{b:1}"), "Invalid NBT path element");
        assert_eq!(err("a..b"), "Invalid NBT path element");
        assert_eq!(err("a[0"), "Expected ']'");
        assert_eq!(err("a[x]"), "Expected integer");
        assert_eq!(err("a]"), "Expected '.'");
        assert_eq!(err("''"), "Invalid NBT path element");
    }

    #[test]
    fn get_finds_and_names_what_is_missing() {
        let data = tag("{a:{b:[1,2,3]},list:[{id:x,n:1},{id:y,n:2}],arr:[I;5,6]}");
        assert_eq!(path("a.b[1]").get(&data).unwrap(), vec![Tag::Int(2)]);
        assert_eq!(path("a.b[-1]").get(&data).unwrap(), vec![Tag::Int(3)]);
        assert_eq!(path("list[{id:y}].n").get(&data).unwrap(), vec![Tag::Int(2)]);
        assert_eq!(path("list[].n").get(&data).unwrap().len(), 2);
        assert_eq!(path("arr[1]").get(&data).unwrap(), vec![Tag::Int(6)]);
        assert_eq!(path("a.c.d").get(&data).unwrap_err(), "Found no elements matching a.c");
        assert_eq!(path("list[{id:z}]").get(&data).unwrap_err(), "Found no elements matching list[{id:z}]");
        assert_eq!(path("{a:{}}.list[].n").count(&data), 2);
        assert_eq!(path("{a:1}.list").count(&data), 0);
    }

    #[test]
    fn set_creates_parents_and_counts_changes() {
        let mut data = tag("{}");
        assert_eq!(path("a.b").set(&mut data, &Tag::Int(1)).unwrap(), 1);
        assert_eq!(path("a.b").set(&mut data, &Tag::Int(1)).unwrap(), 0);
        assert_eq!(data, tag("{a:{b:1}}"));
        assert_eq!(path("l[].x").set(&mut data, &Tag::Byte(1)).unwrap(), 1);
        assert_eq!(data, tag("{a:{b:1},l:[{x:1b}]}"));
        assert_eq!(path("l[0]").set(&mut data, &Tag::Int(3)).unwrap(), 1);
        // `getOrCreateParents` makes `m` an empty list, and `[0]` sets nothing in it.
        assert_eq!(path("m[0]").set(&mut data, &Tag::Int(3)).unwrap(), 0);
        assert_eq!(data.as_compound().unwrap().get("m"), Some(&Tag::List(Vec::new())));
        let mut arr = tag("{a:[B;1b,2b]}");
        assert_eq!(path("a[]").set(&mut arr, &Tag::Byte(7)).unwrap(), 2);
        assert_eq!(arr, tag("{a:[B;7b,7b]}"));
        assert_eq!(path("a[0]").set(&mut arr, &Tag::string("x")).unwrap(), 0);
    }

    #[test]
    fn insert_and_remove_follow_java() {
        let mut data = tag("{l:[1,2]}");
        assert_eq!(path("l").insert(-1, &mut data, &[Tag::Int(3)]).unwrap(), 1);
        assert_eq!(path("l").insert(0, &mut data, &[Tag::Int(0)]).unwrap(), 1);
        assert_eq!(data, tag("{l:[0,1,2,3]}"));
        assert_eq!(path("l").insert(9, &mut data, &[Tag::Int(0)]).unwrap_err(), "Invalid list index: 9");
        assert_eq!(path("new").insert(0, &mut data, &[Tag::Int(5)]).unwrap(), 1);
        let mut s = tag("{s:\"x\"}");
        assert_eq!(path("s").insert(0, &mut s, &[Tag::Int(5)]).unwrap_err(), "Expected a list: got \"x\"");
        assert_eq!(path("l[0]").remove(&mut data), 1);
        assert_eq!(path("l[]").remove(&mut data), 3);
        assert_eq!(path("nothing.here").remove(&mut data), 0);
        assert_eq!(data, tag("{l:[],new:[5]}"));
    }

    #[test]
    fn too_deep_values_are_refused() {
        let mut deep = Tag::Int(0);
        for _ in 0..MAX_DEPTH {
            deep = Tag::List(vec![deep]);
        }
        assert_eq!(path("a").set(&mut tag("{}"), &deep).unwrap_err(), TOO_DEEP);
    }
}
