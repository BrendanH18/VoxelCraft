//! Shared engine and simulation code. Build with `--no-default-features`
//! to exclude desktop window, GPU and audio dependencies.

pub mod advancement;
pub mod agent;
pub mod assets;
pub mod atmosphere;
pub mod bossbar;
pub mod camera;
pub mod capture;
mod checksum;
pub mod color;
pub mod combat_cues;
pub mod commands;
pub mod content;
pub mod control;
pub mod crafting;
pub mod creative;
pub mod datapack;
pub mod dialog;
pub mod enchant;
pub mod entity;
pub mod env_cues;
pub mod equipment;
pub mod event_cues;
pub mod font;
pub mod grindstone;
pub mod interned;
pub mod inventory;
pub mod item;
pub mod java_registry;
pub mod knockback;
pub mod lan;
pub mod loot_data;
pub mod mesh;
pub mod mining;
// v1.13 (docs/mods.md): sandboxed mods.
pub mod mods;
#[path = "audio/music.rs"]
pub mod music;
pub mod nbt;
pub mod optimize;
pub mod particles;
#[cfg(test)]
mod perf_probe;
pub mod performance;
pub mod physics;
pub mod player;
pub mod potion;
// v1.6 Track 4 (DEF-05): resource packs.
pub mod resource_pack;
pub mod rules;
pub mod scoreboard;
pub mod session;
pub mod simulation;
pub mod smithing;
pub mod soak;
pub mod special_dates;
pub mod spectating;
pub mod survival_items;
pub mod text;
pub mod tick_bench;
pub mod title;
pub mod waypoints;
pub mod weapons;
mod workers;
pub mod world;
