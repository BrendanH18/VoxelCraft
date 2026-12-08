//! `ParsedTemplate`: a `dynamic/run_command` template, the macro
//! template functions use (`StringTemplate`, shared with
//! [`crate::commands::function::Template`]) with its source text kept.

use crate::commands::function::Template as Macro;

#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    raw: String,
    parsed: Macro,
}

/// `StringTemplate.isValidVariableName`: letters, digits and `_` (an empty
/// name is valid, as Java's is).
pub fn valid_variable(name: &str) -> bool {
    name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

impl Template {
    /// `ParsedTemplate.parse`: the error is `<raw>: <reason>`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match Macro::parse(raw) {
            Ok(parsed) => Ok(Self { raw: raw.to_string(), parsed }),
            Err(e) => Err(format!("{raw}: {e}")),
        }
    }

    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// `instantiate`: each variable's argument, or nothing for one no
    /// input gives. A line past the command length limit is cut there.
    pub fn instantiate(&self, arguments: &[(&str, String)]) -> String {
        let values: Vec<&str> = self
            .parsed
            .variables()
            .iter()
            .map(|v| arguments.iter().find(|(k, _)| k == v).map_or("", |(_, a)| a.as_str()))
            .collect();
        self.parsed.substitute(&values).unwrap_or_default()
    }
}
