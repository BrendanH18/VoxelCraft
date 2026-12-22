//! Mods for tests: manifests and small WebAssembly modules. The library's
//! and the game's tests both include this file.

use serde_json::{Value, json};

/// A `mod.json` with these keys besides the ones it must have.
pub fn manifest(id: &str, more: Value) -> Vec<u8> {
    let mut m = json!({"id": id, "version": "1.0.0", "api": 1});
    for (k, v) in more.as_object().unwrap() {
        m[k] = v.clone();
    }
    m.to_string().into_bytes()
}

/// A mod that runs every event it is handed as an operation (`puppet.wat`).
pub fn puppet() -> Vec<u8> {
    wat::parse_str(include_str!("puppet.wat")).unwrap()
}

/// A mod that stores what it hears; `answer` may be empty.
pub fn recorder(subscribe: Value, answer: &str) -> Vec<u8> {
    let quoted = |s: &str| s.replace('"', "\\\"");
    let mut request = json!({"op": "events.subscribe"});
    for (k, v) in subscribe.as_object().unwrap() {
        request[k] = v.clone();
    }
    let text = include_str!("recorder.wat")
        .replace("\"SUBSCRIBE\"", &format!("\"{}\"", quoted(&request.to_string())))
        .replace("\"ANSWER\"", &format!("\"{}\"", quoted(answer)));
    wat::parse_str(text).unwrap()
}

/// Client code that runs these requests in `vc_init`, then shows every
/// event it hears in its HUD (`hud_echo.wat`).
#[allow(dead_code)]
pub fn hud_echo(requests: &[Value]) -> Vec<u8> {
    let quoted = |v: &Value| v.to_string().replace('\\', "\\\\").replace('"', "\\\"") + "\\00";
    let requests: String = requests.iter().map(quoted).collect();
    wat::parse_str(include_str!("hud_echo.wat").replace("\"REQUESTS\"", &format!("\"{requests}\""))).unwrap()
}

/// A module with every import, one page of memory and these bodies.
pub fn module(init: &str, event: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
            (import "voxelcraft" "call" (func $call (param i32 i32) (result i32)))
            (import "voxelcraft" "read" (func $read (param i32 i32) (result i32)))
            (import "voxelcraft" "answer" (func $answer (param i32 i32)))
            (import "voxelcraft" "log" (func $log (param i32 i32 i32)))
            (import "voxelcraft" "block_get" (func $block_get (param i32 i32 i32 i32) (result i32)))
            (import "voxelcraft" "block_set" (func $block_set (param i32 i32 i32 i32 i32) (result i32)))
            (import "voxelcraft" "random" (func $random (result i64)))
            (memory (export "memory") 1)
            (global $n (mut i32) (i32.const 0))
            (func $deep (param i32) (result i32)
                (i32.add (call $deep (i32.add (local.get 0) (i32.const 1))) (i32.const 1)))
            (func (export "vc_api") (result i32) (i32.const 1))
            (func (export "vc_init") {init})
            (func (export "vc_event") (param $len i32) {event}))"#
    ))
    .unwrap()
}

/// A mod that runs an event that is an operation, as [`puppet`] does, and
/// stores any other under the next of the keys 0000, 0001, ...
#[allow(dead_code)] // For one of the two files that include this.
pub fn keeper() -> Vec<u8> {
    relay(r#"{"op":"storage.set","key":"0000","value":"#)
}

/// As [`keeper`], but it sends the event to its other half on the channel
/// `<id>:echo`.
#[allow(dead_code)]
pub fn echo(id: &str) -> Vec<u8> {
    relay(&format!(r#"{{"op":"net.send","channel":"{id}:echo","data":"#))
}

#[allow(dead_code)]
fn relay(prefix: &str) -> Vec<u8> {
    let digits = prefix.find("0000").map_or(0, |i| 8192 + i);
    let text = include_str!("relay.wat")
        .replace("\"PREFIX\"", &format!("\"{}\"", prefix.replace('"', "\\\"")))
        .replace("LENGTH", &prefix.len().to_string())
        .replace("DIGITS", &digits.to_string());
    wat::parse_str(text).unwrap()
}
