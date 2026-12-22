//! A mod with commands (`commander.wat`). The library's and the game's tests
//! both include this file.

use serde_json::Value;

/// A mod that runs the requests of `init` when it starts, and at each event
/// stores it, runs the requests of `run`, stores the replies and answers
/// with `answer` if there is one. `then` is WebAssembly text that runs last.
pub fn commander(init: &[Value], run: &[Value], answer: &str, then: &str) -> Vec<u8> {
    let quoted = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let list = |all: &[Value]| all.iter().map(|v| quoted(&v.to_string()) + "\\00").collect::<String>();
    let text = include_str!("commander.wat")
        .replace("\"INIT\"", &format!("\"{}\"", list(init)))
        .replace("\"RUN\"", &format!("\"{}\"", list(run)))
        .replace("\"ANSWER\"", &format!("\"{}\"", quoted(answer)))
        .replace("(;THEN;)", then);
    wat::parse_str(text).unwrap()
}
