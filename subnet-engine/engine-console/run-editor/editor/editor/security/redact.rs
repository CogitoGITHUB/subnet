const SECRET_WORDS: &[&str] = &[
    "api_key",
    "api-key",
    "apikey",
    "password",
    "passwd",
    "secret",
    "token",
    "authorization",
    "sk-",
    "bearer ",
    "-----begin",
];

fn names_a_credential(line: &str) -> bool {
    let line = line.to_lowercase();
    SECRET_WORDS
        .iter()
        .any(|word| line.contains(&word.to_lowercase()))
}

fn index_of(line: &str, piece: &str) -> Option<usize> {
    line.find(piece)
}

fn separator_at(line: &str) -> Option<usize> {
    match (index_of(line, ":"), index_of(line, "=")) {
        (None, None) => None,
        (Some(colon), None) => Some(colon),
        (None, Some(equals)) => Some(equals),
        (Some(colon), Some(equals)) => Some(colon.min(equals)),
    }
}

fn hide_value(line: &str) -> String {
    match separator_at(line) {
        Some(at) => format!("{}[redacted]", &line[..at]),
        None => "[redacted]".to_string(),
    }
}

pub fn redact_text(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            if names_a_credential(line) {
                hide_value(line)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
