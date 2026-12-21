//! Java's registry holder sets. A tag expands to references, so replacing a
//! provider still affects every list naming it. All resolution uses the
//! registry being validated or evaluated, never a process-wide lookup.

use std::collections::BTreeMap;

use super::function::Kind;
use super::number::{Float, Int};
use super::slot::SlotSource;
use super::table::TableRef;
use super::{Condition, Function, Registries, Value, builtin, full_id};
use crate::datapack::{DataPacks, files::resolve_tags};

#[derive(Clone, Debug, PartialEq)]
pub enum HolderSet<T> {
    List(Vec<T>),
    Tag(String),
}

impl<T> HolderSet<T> {
    pub(super) fn parse(v: &Value, parse: impl Fn(&Value) -> Result<T, String>) -> Result<Self, String> {
        match v {
            Value::String(s) if s.starts_with('#') => Ok(Self::Tag(full_id(s))),
            Value::Array(list) => list.iter().map(parse).collect::<Result<_, _>>().map(Self::List),
            one => Ok(Self::List(vec![parse(one)?])),
        }
    }

    pub(super) fn resolve<'a>(&'a self, registries: Option<&'a Registries>) -> Option<&'a [T]>
    where
        T: Member,
    {
        match self {
            Self::List(list) => Some(list),
            Self::Tag(tag) => T::tags(&registries?.sets).get(tag).map(Vec::as_slice),
        }
    }
}

type Tags<T> = BTreeMap<String, Vec<T>>;

pub(super) trait Member: Sized {
    const REGISTRY: &'static str;
    fn tags(sets: &Sets) -> &Tags<Self>;
}

macro_rules! sets {
    ($($name:ident: $ty:ty = $id:literal),+ $(,)?) => {
        #[derive(Default, Debug)]
        pub(super) struct Sets {
            $($name: Tags<$ty>),+
        }
        $(impl Member for $ty {
            const REGISTRY: &'static str = $id;
            fn tags(sets: &Sets) -> &Tags<Self> {
                &sets.$name
            }
        })+
    };
}

sets! {
    predicates: Condition = "predicate",
    modifiers: Function = "item_modifier",
    tables: TableRef = "loot_table",
    sources: SlotSource = "slot_source",
    ints: Int = "context_int_provider",
    floats: Float = "context_float_provider",
}

fn load<T: Member>(packs: &DataPacks, known: impl Fn(&str) -> bool, reference: impl Fn(String) -> T) -> Tags<T> {
    let folder = format!("tags/{}", T::REGISTRY);
    resolve_tags(&packs.tags(&folder), known)
        .into_iter()
        .map(|(key, ids)| (key, ids.into_iter().map(&reference).collect()))
        .collect()
}

impl Sets {
    pub(super) fn load(packs: &DataPacks, r: &Registries) -> Self {
        Self {
            predicates: load(
                packs,
                |id| r.predicates.contains_key(id) || builtin::predicate(id).is_some(),
                Condition::Reference,
            ),
            modifiers: load(
                packs,
                |id| r.item_modifiers.contains_key(id),
                |id| Function { condition: None, kind: Kind::Reference(id) },
            ),
            tables: load(packs, |id| r.loot_tables.contains_key(id) || builtin::table(id).is_some(), TableRef::Id),
            sources: load(packs, |id| r.slot_sources.contains_key(id), SlotSource::Reference),
            ints: load(packs, |id| Int::lookup(Some(r), id).is_some(), Int::Reference),
            floats: load(packs, |id| Float::lookup(Some(r), id).is_some(), Float::Reference),
        }
    }
}
