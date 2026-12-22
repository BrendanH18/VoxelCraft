//! [`call`], which every operation goes through, and its [`Error`].

use std::fmt;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::raw;

/// Why an operation didn't work, as one line of text. It names the operation.
///
/// ```
/// use voxelcraft_mod::{Error, Result};
///
/// fn price(text: &str) -> Result<u32> {
///     text.parse().map_err(|_| Error::new(format!("{text} isn't a price")))
/// }
/// assert_eq!(price("ten").unwrap_err().to_string(), "ten isn't a price");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

/// What most functions here return. Alone it is `Result<(), Error>`.
pub type Result<T = (), E = Error> = std::result::Result<T, E>;

impl Error {
    /// An error of the mod's own.
    pub fn new(text: impl Into<String>) -> Error {
        Error(text.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(text: String) -> Error {
        Error(text)
    }
}

impl From<&str> for Error {
    fn from(text: &str) -> Error {
        Error(text.to_owned())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Error {
        Error(e.to_string())
    }
}

/// The game's reply: `{"ok": value}` or `{"error": "text"}`.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Reply<T> {
    Ok(T),
    Error(String),
}

/// Runs any operation of `docs/mods.md` by its name. `args` is an object
/// ([`json!`](crate::json)), or `Value::Null` for an operation without
/// arguments. The modules of this crate have typed functions for them; this
/// is for the ones they don't have.
///
/// ```no_run
/// use voxelcraft_mod::{call, json};
/// # fn f() -> voxelcraft_mod::Result {
/// let keys = call("storage.keys", json!({"prefix": "home."}))?;
/// # Ok(()) }
/// ```
pub fn call(op: &str, args: Value) -> Result<Value> {
    call_as(op, args)
}

/// [`call`], with the reply read into a type of yours.
///
/// ```no_run
/// use voxelcraft_mod::{call_as, json};
/// # fn f() -> voxelcraft_mod::Result {
/// let keys: Vec<String> = call_as("storage.keys", json!({}))?;
/// # Ok(()) }
/// ```
pub fn call_as<T: DeserializeOwned>(op: &str, args: Value) -> Result<T> {
    let reply = send(op, args)?;
    match serde_json::from_slice(&reply) {
        Ok(Reply::Ok(value)) => Ok(value),
        Ok(Reply::Error(text)) => Err(Error(format!("{op}: {text}"))),
        Err(e) => Err(Error(format!("{op}: its reply has another form than expected: {e}"))),
    }
}

/// The part that is the same for every type.
fn send(op: &str, args: Value) -> Result<Vec<u8>> {
    let mut request = match args {
        Value::Object(args) => args,
        Value::Null => Map::new(),
        _ => return Err(Error(format!("{op}: its arguments must be an object"))),
    };
    request.insert("op".into(), op.into());
    Ok(raw::call(&serde_json::to_vec(&request)?))
}

/// A type for an operation with several arguments that can be left out. The
/// function of the operation's name makes one with the arguments it needs,
/// the type's methods add others, and `run` does it.
macro_rules! request {
    ($(#[$doc:meta])* $name:ident = $op:literal -> $reply:ty) => {
        $(#[$doc])*
        #[derive(Clone, Debug)]
        #[must_use = "nothing happens until `run`"]
        pub struct $name(serde_json::Value);

        impl $name {
            fn set(mut self, argument: &str, value: impl serde::Serialize) -> $name {
                self.0[argument] = serde_json::json!(value);
                self
            }

            /// Does it.
            pub fn run(self) -> crate::Result<$reply> {
                crate::call_as($op, self.0)
            }
        }
    };
}
pub(crate) use request;
