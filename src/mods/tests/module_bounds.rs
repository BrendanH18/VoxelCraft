//! v1.13 Track 12: what a module may have before it is compiled. Real
//! compilers' output fits with room to spare, also without optimisation, and
//! modules made to be slow or large to compile don't.

use super::*;
use crate::mods::runtime::Code;

/// A module with these parts beside the exports every mod has.
fn with(parts: &str) -> Vec<u8> {
    let text = format!(
        r#"(module {parts}
            (memory (export "memory") 1)
            (func (export "vc_api") (result i32) (i32.const 1))
            (func (export "vc_init"))
            (func (export "vc_event") (param i32)))"#
    );
    wat::parse_str(text).unwrap()
}

/// `count` functions with a body of 45 bytes.
fn functions(count: usize) -> String {
    let one = format!("(func {})", "(drop (i32.const 1000000))".repeat(8));
    one.repeat(count)
}

#[track_caller]
fn refused(parts: &str, says: &str) {
    let error = Code::compile(&with(parts)).unwrap_err();
    assert!(error.contains(says), "{error}");
}

#[test]
fn a_large_build_without_optimisation_is_taken() {
    // What regex, toml, nalgebra and petgraph in one mod came to.
    Code::compile(&with(&functions(12_011))).unwrap();
    Code::compile(&with(&functions(limits::FUNCTIONS as usize - 3))).unwrap();
    // A small module isn't held to an average.
    Code::compile(&with(&"(func)".repeat(200))).unwrap();
    Code::compile(&with(&format!("(func (param {}))", "i32 ".repeat(limits::PARAMETERS)))).unwrap();
}

#[test]
fn modules_made_to_be_slow_to_compile_are_refused() {
    refused(&functions(limits::FUNCTIONS as usize), "50003 functions, and a mod may have 50000");
    refused(&"(func)".repeat(5_000), "less than 40 bytes on average");
    refused(&"(global i32 (i32.const 0))".repeat(1_001), "1001 globals");
    refused(&"(table 0 funcref)".repeat(101), "101 tables");
    refused(&"(elem funcref)".repeat(1_001), "1001 element segments");
    refused(&"(data \"\")".repeat(1_001), "1001 data segments");
    let many = "i32 ".repeat(limits::PARAMETERS + 1);
    refused(&format!("(func (param {many}))"), "more than 32 parameters or results");
    refused(&format!("(func (result {many}) (unreachable))"), "more than 32 parameters or results");
    // A block's results are a type of the module too.
    refused(&format!("(func (block (result {many}) (unreachable)) (unreachable))"), "more than 32 parameters");
}

#[test]
fn a_damaged_module_is_refused_wherever_it_is_cut() {
    let whole = with(&functions(3));
    for end in 8..whole.len() {
        assert!(Code::compile(&whole[..end]).is_err(), "{end} of {}", whole.len());
    }
    for at in 8..whole.len() {
        let mut bytes = whole.clone();
        bytes[at] = 0xff;
        let _ = Code::compile(&bytes);
    }
}
