//! Translation of `entry/dispatch/dispatch-keys.rkt`.
//!
//! Exposes the same two command verbs:
//!
//! * [`routes_walk`] prints, for a layer, the route each of its keys resolves
//!   to;
//! * [`keys_verb`] resolves raw hex key codes to key names and prints the
//!   route for each name.

// ---------------------------------------------------------------------------
// Translated functions
// ---------------------------------------------------------------------------

/// Walks the routes for a layer.
///
/// `args` is `(layer claims ...)`: the layer defaults to `"visual"`, and the
/// remaining strings are the program's claims.
pub fn routes_walk(args: &[String]) {
    let layer = args.first().map(String::as_str).unwrap_or("visual");
    let claims: &[String] = args.get(1..).unwrap_or(&[]);

    let reserved = reserved_prefix();

    let keys = if args.is_empty() {
        let mut keys = Vec::with_capacity(1);
        keys.push(reserved.to_string());
        keys.extend(keys_of(layer).into_iter().map(|entry| entry.0));
        keys
    } else {
        vec![reserved.to_string()]
    };

    let claims_text = if claims.is_empty() {
        "none".to_string()
    } else {
        claims.join(" ")
    };
    print_line(&format!(
        "layer: {layer}  program claims: {claims_text}  reserved prefix: {reserved}"
    ));

    for answer in route_walk(&keys, claims, layer) {
        print_line(&route_line(&answer));
    }
}

/// Resolves hex key codes for a layer and prints the route of every key name.
///
/// `args` is `(layer hex ...)`: the layer defaults to `"visual"`.
pub fn keys_verb(args: &[String]) {
    let layer = args.first().map(String::as_str).unwrap_or("visual");
    let hexes: &[String] = args.get(1..).unwrap_or(&[]);

    for hex in hexes {
        let names = key_names(&hex_to_bytes(hex));
        if names.is_empty() {
            print_line(&format!("{hex} -> no key"));
        } else {
            for name in names {
                let answer = route_of_key(&name, &[], layer);
                let first = &answer[0];
                let second = &answer[1];
                let second = if second.is_empty() {
                    "-"
                } else {
                    second.as_str()
                };
                print_line(&format!("{name} -> {first} {second}"));
            }
        }
    }
}

/// Prints one line to the console.
fn print_line(line: &str) {
    use std::io::Write;

    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    writeln!(output, "{line}").expect("writing to stdout");
}

// ---------------------------------------------------------------------------
// Bindings imported from sibling Racket modules
//
// Their Rust counterparts live in other translated modules; these
// placeholders keep this file self-contained without inventing behaviour.
// ---------------------------------------------------------------------------

/// From `../../routes/keymaps-shared.rkt`.
fn reserved_prefix() -> &'static str {
    todo!("reserved-prefix is defined in routes/keymaps-shared.rkt")
}

/// From `../../routes/keymaps-shared.rkt`.
///
/// Racket returns a list of pairs; this file only uses each pair's car (the
/// key), so the pair is modelled as a tuple.
fn keys_of(_layer: &str) -> Vec<(String, String)> {
    todo!("keys-of is defined in routes/keymaps-shared.rkt")
}

/// From `../../routes/routes.rkt`.
fn route_walk(_keys: &[String], _claims: &[String], _layer: &str) -> Vec<String> {
    todo!("route-walk is defined in routes/routes.rkt")
}

/// From `../../routes/routes.rkt`.
fn route_line(_answer: &str) -> String {
    todo!("route-line is defined in routes/routes.rkt")
}

/// From `../../routes/keyboard.rkt`.
fn hex_to_bytes(_hex: &str) -> Vec<u8> {
    todo!("hex->bytes is defined in routes/keyboard.rkt")
}

/// From `../../routes/keyboard.rkt`.
fn key_names(_bytes: &[u8]) -> Vec<String> {
    todo!("key-names is defined in routes/keyboard.rkt")
}

/// From `../../routes/routes.rkt`.
fn route_of_key(_name: &str, _claims: &[String], _layer: &str) -> Vec<String> {
    todo!("route-of-key is defined in routes/routes.rkt")
}
