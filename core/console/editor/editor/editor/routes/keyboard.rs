//! Keyboard routing helpers: key decoding, key encoding, and key routing.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Data returned by the hot-path service.
pub type HotData = HashMap<String, String>;

/// A response from the hot-path service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Response {
    pub ok: bool,
    pub data: HotData,
}

impl Response {
    pub fn success(data: HotData) -> Self {
        Self { ok: true, data }
    }

    pub fn failure() -> Self {
        Self::default()
    }
}

/// A decoded key run: the key name and the number of bytes it consumed.
pub type KeyRun = (String, Option<i64>);

/// The layer and binding selected for a key.
pub type KeyRoute = (String, String);

/// Callback that answers hot-path requests.
pub type HotPathHandler = dyn Fn(&str, &HotData) -> Response + Send + Sync;

/// Callback that looks up a key binding in a layer.
pub type BindingLookup = dyn Fn(&str, &str) -> Option<String> + Send + Sync;

static HOT_PATH: OnceLock<Arc<HotPathHandler>> = OnceLock::new();
static BINDING_LOOKUP: OnceLock<Arc<BindingLookup>> = OnceLock::new();

/// Installs the hot-path request handler.
pub fn set_hot_path(handler: Arc<HotPathHandler>) -> Result<(), Arc<HotPathHandler>> {
    HOT_PATH.set(handler)
}

/// Installs the key-binding lookup.
pub fn set_binding_lookup(lookup: Arc<BindingLookup>) -> Result<(), Arc<BindingLookup>> {
    BINDING_LOOKUP.set(lookup)
}

fn ask_hot(command: &str, params: &HotData) -> Response {
    match HOT_PATH.get() {
        Some(handler) => handler(command, params),
        None => Response::failure(),
    }
}

fn response_ok(answer: &Response) -> bool {
    answer.ok
}

fn response_data(answer: &Response) -> &HotData {
    &answer.data
}

fn binding_of(layer: &str, key: &str) -> Option<String> {
    BINDING_LOOKUP
        .get()
        .and_then(|lookup| lookup(layer, key))
}

/// Returns the names of the keys in `bytes`.
pub fn key_names(bytes: &[u8]) -> Vec<String> {
    key_runs(bytes)
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// Splits `bytes` into key runs.
pub fn key_runs(bytes: &[u8]) -> Vec<KeyRun> {
    let mut params = HotData::new();
    params.insert("bytes".to_owned(), bytes_to_hex(bytes));

    let answer = ask_hot("keys", &params);
    if response_ok(&answer) {
        let data = response_data(&answer);
        runs_of(
            data.get("names").map(String::as_str).unwrap_or(""),
            data.get("lengths").map(String::as_str).unwrap_or(""),
        )
    } else {
        Vec::new()
    }
}

fn runs_of(names: &str, lengths: &str) -> Vec<KeyRun> {
    if names.is_empty() {
        return Vec::new();
    }

    names
        .split(' ')
        .zip(lengths.split(','))
        .map(|(name, length)| (name.to_owned(), length.parse::<i64>().ok()))
        .collect()
}

/// Encodes bytes as lowercase hexadecimal.
pub fn bytes_to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{:02x}", *byte).expect("writing to a String cannot fail");
    }
    hex
}

/// Routes a key to a layer and binding.
pub fn route_of_key<C: ?Sized>(key: &str, _program_claims: &C, layer: &str) -> KeyRoute {
    if let Some(bound) = binding_of(layer, key) {
        (layer.to_owned(), bound)
    } else if layer == "write" && text_key(key) {
        (layer.to_owned(), key.to_owned())
    } else {
        ("unclaimed".to_owned(), String::new())
    }
}

/// Returns whether `key` is a single printable text key.
pub fn text_key(key: &str) -> bool {
    key.chars().count() == 1
        && !key.starts_with("C-")
        && !key.starts_with("M-")
        && !key.starts_with("S-")
}

/// Returns the bytes of a key as hexadecimal.
pub fn key_bytes(name: &str) -> String {
    let mut params = HotData::new();
    params.insert("name".to_owned(), name.to_owned());

    let answer = ask_hot("key-bytes", &params);
    if response_ok(&answer) {
        response_data(&answer)
            .get("bytes")
            .cloned()
            .unwrap_or_default()
    } else {
        String::new()
    }
}

/// Decodes a hexadecimal string into bytes.
///
/// A pair that is not valid hexadecimal is kept as `None`.
pub fn hex_to_bytes(hex: &str) -> Vec<Option<u8>> {
    let chars: Vec<char> = hex.chars().collect();
    let digits: Vec<char> = chars
        .iter()
        .copied()
        .filter(|c| char_hex_digit(*c))
        .collect();

    let mut bytes = Vec::with_capacity(digits.len() / 2);
    let mut at = 0;
    while at + 1 < digits.len() {
        let pair: String = chars[at..at + 2].iter().copied().collect();
        bytes.push(u8::from_str_radix(&pair, 16).ok());
        at += 2;
    }
    bytes
}

fn char_hex_digit(c: char) -> bool {
    c.is_numeric() || 'a' <= c || c <= 'f' || 'A' <= c || c <= 'F'
}
