//! tools/repl.rs -- a persistent namespace for this project.
//!
//! WHY: on this phone starting a fresh interpreter costs anywhere between
//! 0.29s and 1.12s for the SAME empty program. That spread is filesystem
//! variance under proot, not compute. Paying it once and staying resident
//! beats any packaging change.
//!
//! HOW: load the project's core modules once, then accept expressions on
//! stdin and print each result. After the first line, probes are
//! microseconds instead of a fresh process.
//!
//! Use: run the repl binary, then type one expression per line.
//! No timers, no polling, no sleeps (D-015): the loop blocks on stdin
//! and EOF is the only exit.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, BufRead, Write};
use std::rc::Rc;

/// The core modules loaded up front so per-probe cost stays near zero.
const CORE: &[&str] = &[
    "package-manager/src/errors/error-type.rkt",
    "package-manager/src/git/git-commit.rkt",
    "package-manager/src/git/git-env.rkt",
    "package-manager/src/git/vault-lock.rkt",
    "package-manager/src/spec/version.rkt",
    "package-manager/src/spec/spec.rkt",
    "package-manager/src/spec/spec-read.rkt",
    "package-manager/src/spec/resolve.rkt",
    "package-manager/src/spec/plan.rkt",
    "package-manager/src/narration/print-console.rkt",
    "package-manager/src/narration/event-text.rkt",
    "package-manager/src/store/lockfile.rkt",
    "package-manager/src/machine/cancel.rkt",
];

/// Names bound in the global environment of a fresh namespace.
const BUILTINS: &[&str] = &[
    "+",
    "-",
    "*",
    "/",
    "=",
    "<",
    ">",
    "<=",
    ">=",
    "not",
    "equal?",
    "list",
    "cons",
    "car",
    "cdr",
    "null?",
    "pair?",
    "list?",
    "length",
    "append",
    "reverse",
    "list-ref",
    "apply",
    "map",
    "for-each",
    "string-append",
    "string=?",
    "string-prefix?",
    "string-trim",
    "string-length",
    "substring",
    "string->number",
    "number->string",
    "string->symbol",
    "symbol->string",
    "display",
    "newline",
    "printf",
    "print",
    "write",
    "void",
    "error",
    "path->string",
    "string->path",
    "path->complete-path",
    "file-exists?",
];

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum Value {
    Void,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Sym(String),
    List(Vec<Value>),
    Lambda(Rc<Lambda>),
    Builtin(&'static str),
}

#[derive(Clone)]
struct Lambda {
    params: Vec<String>,
    rest: Option<String>,
    body: Vec<Value>,
    env: usize,
}

impl Value {
    /// The `display` form: strings lose their quotes, everything else is
    /// written the same way `write` prints it.
    fn display(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            other => other.to_string(),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Void => write!(f, "#<void>"),
            Value::Bool(true) => write!(f, "#t"),
            Value::Bool(false) => write!(f, "#f"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Float(x) => write_float(f, *x),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Sym(s) => write!(f, "{s}"),
            Value::List(items) => {
                write!(f, "(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        write!(f, " ")?;
                    }
                    write!(f, "{item}")?;
                }
                write!(f, ")")
            }
            Value::Lambda(_) => write!(f, "#<procedure>"),
            Value::Builtin(name) => write!(f, "#<procedure:{name}>"),
        }
    }
}

fn write_float(f: &mut fmt::Formatter<'_>, x: f64) -> fmt::Result {
    if x.is_nan() {
        write!(f, "+nan.0")
    } else if x == f64::INFINITY {
        write!(f, "+inf.0")
    } else if x == f64::NEG_INFINITY {
        write!(f, "-inf.0")
    } else if x.fract() == 0.0 {
        write!(f, "{x:.1}")
    } else {
        write!(f, "{x}")
    }
}

// ---------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------

struct Reader {
    chars: Vec<char>,
    pos: usize,
}

impl Reader {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(i, c)| self.chars.get(self.pos + i) == Some(&c))
    }

    fn at_lang_directive(&self) -> bool {
        self.starts_with("#lang")
            && self
                .chars
                .get(self.pos + 5)
                .map_or(true, |c| c.is_whitespace())
    }

    /// Skip whitespace, `;` line comments and nested `#| ... |#` block
    /// comments.
    fn skip_space(&mut self) -> Result<(), String> {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.pos += 1;
                }
                Some(';') => {
                    while let Some(c) = self.next() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                Some('#') if self.chars.get(self.pos + 1) == Some(&'|') => {
                    self.pos += 2;
                    let mut depth = 1;
                    while depth > 0 {
                        match self.next() {
                            None => {
                                return Err("read: unterminated block comment".to_string());
                            }
                            Some('|') if self.peek() == Some('#') => {
                                self.pos += 1;
                                depth -= 1;
                            }
                            Some('#') if self.peek() == Some('|') => {
                                self.pos += 1;
                                depth += 1;
                            }
                            _ => {}
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    /// Read one datum, or `None` at end of input.
    fn read(&mut self) -> Result<Option<Value>, String> {
        self.skip_space()?;
        if self.at_lang_directive() {
            while let Some(c) = self.next() {
                if c == '\n' {
                    break;
                }
            }
            return self.read();
        }
        let c = match self.peek() {
            Some(c) => c,
            None => return Ok(None),
        };
        match c {
            '(' | '[' | '{' => {
                self.pos += 1;
                self.read_list().map(Some)
            }
            ')' | ']' | '}' => Err("read: unexpected closing bracket".to_string()),
            '\'' => {
                self.pos += 1;
                let value = self
                    .read()?
                    .ok_or_else(|| "read: expected an expression after quote".to_string())?;
                Ok(Some(Value::List(vec![
                    Value::Sym("quote".to_string()),
                    value,
                ])))
            }
            '"' => {
                self.pos += 1;
                self.read_string().map(Some)
            }
            _ => self.read_atom().map(Some),
        }
    }

    fn read_list(&mut self) -> Result<Value, String> {
        let mut items = Vec::new();
        loop {
            self.skip_space()?;
            match self.peek() {
                None => return Err("read: expected a closing bracket".to_string()),
                Some(')') | Some(']') | Some('}') => {
                    self.pos += 1;
                    return Ok(Value::List(items));
                }
                _ => {
                    let value = self
                        .read()?
                        .ok_or_else(|| "read: unexpected end of input".to_string())?;
                    items.push(value);
                }
            }
        }
    }

    fn read_string(&mut self) -> Result<Value, String> {
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err("read: unterminated string".to_string()),
                Some('"') => return Ok(Value::Str(out)),
                Some('\\') => match self.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('a') => out.push('\u{7}'),
                    Some('\\') => out.push('\\'),
                    Some('"') => out.push('"'),
                    Some(other) => out.push(other),
                    None => return Err("read: unterminated string".to_string()),
                },
                Some(c) => out.push(c),
            }
        }
    }

    fn read_atom(&mut self) -> Result<Value, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_whitespace()
                || matches!(c, '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | ';')
            {
                break;
            }
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().copied().collect();
        if text.is_empty() {
            return Err("read: empty token".to_string());
        }
        match text.as_str() {
            "#t" | "#true" => Ok(Value::Bool(true)),
            "#f" | "#false" => Ok(Value::Bool(false)),
            _ => {
                if let Ok(n) = text.parse::<i64>() {
                    return Ok(Value::Int(n));
                }
                if let Ok(x) = text.parse::<f64>() {
                    return Ok(Value::Float(x));
                }
                Ok(Value::Sym(text))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Namespace
// ---------------------------------------------------------------------------

struct Env {
    vars: HashMap<String, Value>,
    parent: Option<usize>,
}

struct Namespace {
    envs: Vec<Env>,
    global: usize,
    modules: HashSet<String>,
}

impl Namespace {
    fn new() -> Self {
        let mut vars = HashMap::new();
        for name in BUILTINS {
            vars.insert((*name).to_string(), Value::Builtin(*name));
        }
        Self {
            envs: vec![Env {
                vars,
                parent: None,
            }],
            global: 0,
            modules: HashSet::new(),
        }
    }

    fn lookup(&self, mut env: usize, name: &str) -> Option<Value> {
        loop {
            if let Some(value) = self.envs[env].vars.get(name) {
                return Some(value.clone());
            }
            match self.envs[env].parent {
                Some(parent) => env = parent,
                None => return None,
            }
        }
    }

    fn define(&mut self, env: usize, name: &str, value: Value) {
        self.envs[env].vars.insert(name.to_string(), value);
    }

    fn assign(&mut self, mut env: usize, name: &str, value: Value) -> Result<(), String> {
        loop {
            if self.envs[env].vars.contains_key(name) {
                self.envs[env].vars.insert(name.to_string(), value);
                return Ok(());
            }
            match self.envs[env].parent {
                Some(parent) => env = parent,
                None => {
                    return Err(format!(
                        "set!: cannot set variable before its definition: {name}"
                    ))
                }
            }
        }
    }

    fn child(&mut self, parent: usize) -> usize {
        self.envs.push(Env {
            vars: HashMap::new(),
            parent: Some(parent),
        });
        self.envs.len() - 1
    }

    /// Load a module once. Its forms are evaluated in the global namespace,
    /// so the definitions it makes are visible to later probes.
    fn load(&mut self, path: &str) -> Result<(), String> {
        if self.modules.contains(path) {
            return Ok(());
        }
        let source = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        self.modules.insert(path.to_string());
        let result = self.eval_source(&source);
        if result.is_err() {
            self.modules.remove(path);
        }
        result
    }

    fn eval_source(&mut self, source: &str) -> Result<(), String> {
        let mut reader = Reader::new(source);
        while let Some(expr) = reader.read()? {
            let global = self.global;
            self.eval(&expr, global)?;
        }
        Ok(())
    }

    fn eval_line(&mut self, line: &str) -> Result<Option<Value>, String> {
        let mut reader = Reader::new(line);
        let expr = reader
            .read()?
            .ok_or_else(|| "read: expected an expression".to_string())?;
        let global = self.global;
        let value = self.eval(&expr, global)?;
        if matches!(&value, Value::Void) {
            Ok(None)
        } else {
            Ok(Some(value))
        }
    }

    fn eval(&mut self, expr: &Value, env: usize) -> Result<Value, String> {
        match expr {
            Value::Sym(name) => self.lookup(env, name).ok_or_else(|| {
                format!("{name}: undefined; cannot reference an identifier before its definition")
            }),
            Value::List(items) if items.is_empty() => Ok(Value::List(Vec::new())),
            Value::List(items) => {
                if let Value::Sym(head) = &items[0] {
                    match head.as_str() {
                        "quote" => {
                            if items.len() != 2 {
                                return Err("quote: bad syntax".to_string());
                            }
                            return Ok(items[1].clone());
                        }
                        "if" => {
                            if items.len() < 3 || items.len() > 4 {
                                return Err("if: bad syntax".to_string());
                            }
                            let test = self.eval(&items[1], env)?;
                            if truthy(&test) {
                                return self.eval(&items[2], env);
                            }
                            return if items.len() == 4 {
                                self.eval(&items[3], env)
                            } else {
                                Ok(Value::Void)
                            };
                        }
                        "define" => {
                            if items.len() < 3 {
                                return Err("define: bad syntax".to_string());
                            }
                            match &items[1] {
                                Value::Sym(name) => {
                                    let value = self.eval(&items[2], env)?;
                                    self.define(env, name, value);
                                }
                                Value::List(signature) if !signature.is_empty() => {
                                    let name = match &signature[0] {
                                        Value::Sym(s) => s.clone(),
                                        _ => {
                                            return Err(
                                                "define: expected a function name".to_string()
                                            )
                                        }
                                    };
                                    let (params, rest) = parse_params(&signature[1..])?;
                                    let lambda = Lambda {
                                        params,
                                        rest,
                                        body: items[2..].to_vec(),
                                        env,
                                    };
                                    self.define(
                                        env,
                                        &name,
                                        Value::Lambda(Rc::new(lambda)),
                                    );
                                }
                                _ => return Err("define: bad syntax".to_string()),
                            }
                            return Ok(Value::Void);
                        }
                        "set!" => {
                            if items.len() != 3 {
                                return Err("set!: bad syntax".to_string());
                            }
                            let name = match &items[1] {
                                Value::Sym(s) => s.clone(),
                                _ => return Err("set!: expected an identifier".to_string()),
                            };
                            let value = self.eval(&items[2], env)?;
                            self.assign(env, &name, value)?;
                            return Ok(Value::Void);
                        }
                        "lambda" | "λ" => {
                            if items.len() < 3 {
                                return Err("lambda: bad syntax".to_string());
                            }
                            let signature = match &items[1] {
                                Value::List(p) => p,
                                _ => {
                                    return Err(
                                        "lambda: expected a parameter list".to_string()
                                    )
                                }
                            };
                            let (params, rest) = parse_params(signature)?;
                            return Ok(Value::Lambda(Rc::new(Lambda {
                                params,
                                rest,
                                body: items[2..].to_vec(),
                                env,
                            })));
                        }
                        "begin" | "#%module-begin" => {
                            let mut result = Value::Void;
                            for item in &items[1..] {
                                result = self.eval(item, env)?;
                            }
                            return Ok(result);
                        }
                        "and" => {
                            let mut result = Value::Bool(true);
                            for item in &items[1..] {
                                result = self.eval(item, env)?;
                                if !truthy(&result) {
                                    return Ok(result);
                                }
                            }
                            return Ok(result);
                        }
                        "or" => {
                            for item in &items[1..] {
                                let result = self.eval(item, env)?;
                                if truthy(&result) {
                                    return Ok(result);
                                }
                            }
                            return Ok(Value::Bool(false));
                        }
                        "when" | "unless" => {
                            if items.len() < 2 {
                                return Err(format!("{head}: bad syntax"));
                            }
                            let test = self.eval(&items[1], env)?;
                            let run = if head == "when" {
                                truthy(&test)
                            } else {
                                !truthy(&test)
                            };
                            if !run {
                                return Ok(Value::Void);
                            }
                            let mut result = Value::Void;
                            for body in &items[2..] {
                                result = self.eval(body, env)?;
                            }
                            return Ok(result);
                        }
                        "cond" => {
                            for clause in &items[1..] {
                                let parts = match clause {
                                    Value::List(parts) if !parts.is_empty() => parts,
                                    _ => return Err("cond: bad clause".to_string()),
                                };
                                let is_else =
                                    matches!(&parts[0], Value::Sym(s) if s == "else");
                                let test = if is_else {
                                    Value::Bool(true)
                                } else {
                                    self.eval(&parts[0], env)?
                                };
                                if truthy(&test) {
                                    if parts.len() == 1 {
                                        return Ok(test);
                                    }
                                    let mut result = Value::Void;
                                    for body in &parts[1..] {
                                        result = self.eval(body, env)?;
                                    }
                                    return Ok(result);
                                }
                            }
                            return Ok(Value::Void);
                        }
                        "let" => {
                            if items.len() < 3 {
                                return Err("let: bad syntax".to_string());
                            }
                            if let Value::Sym(name) = &items[1] {
                                // Named let: bind the loop name in the body
                                // environment, then call it.
                                if items.len() < 4 {
                                    return Err("let: bad syntax".to_string());
                                }
                                let bindings = match &items[2] {
                                    Value::List(b) => b,
                                    _ => {
                                        return Err(
                                            "let: expected a binding list".to_string()
                                        )
                                    }
                                };
                                let child = self.child(env);
                                let mut params = Vec::new();
                                let mut call_args = Vec::new();
                                for binding in bindings {
                                    let pair = match binding {
                                        Value::List(p) if p.len() == 2 => p,
                                        _ => return Err("let: bad binding".to_string()),
                                    };
                                    let param = match &pair[0] {
                                        Value::Sym(s) => s.clone(),
                                        _ => {
                                            return Err(
                                                "let: expected an identifier".to_string()
                                            )
                                        }
                                    };
                                    let value = self.eval(&pair[1], env)?;
                                    params.push(param);
                                    call_args.push(value);
                                }
                                let lambda = Lambda {
                                    params,
                                    rest: None,
                                    body: items[3..].to_vec(),
                                    env: child,
                                };
                                self.define(
                                    child,
                                    name,
                                    Value::Lambda(Rc::new(lambda)),
                                );
                                let function = self
                                    .lookup(child, name)
                                    .expect("the loop name was just defined");
                                return self.apply(function, call_args);
                            }
                            let bindings = match &items[1] {
                                Value::List(b) => b,
                                _ => {
                                    return Err("let: expected a binding list".to_string())
                                }
                            };
                            let child = self.child(env);
                            for binding in bindings {
                                let pair = match binding {
                                    Value::List(p) if p.len() == 2 => p,
                                    _ => return Err("let: bad binding".to_string()),
                                };
                                let name = match &pair[0] {
                                    Value::Sym(s) => s.clone(),
                                    _ => {
                                        return Err(
                                            "let: expected an identifier".to_string()
                                        )
                                    }
                                };
                                let value = self.eval(&pair[1], env)?;
                                self.define(child, &name, value);
                            }
                            let mut result = Value::Void;
                            for body in &items[2..] {
                                result = self.eval(body, child)?;
                            }
                            return Ok(result);
                        }
                        "require" => {
                            for spec in &items[1..] {
                                if let Value::List(parts) = spec {
                                    if !parts.is_empty()
                                        && matches!(&parts[0], Value::Sym(s) if s == "file")
                                    {
                                        match parts.get(1) {
                                            Some(Value::Str(path)) => self.load(path)?,
                                            _ => {
                                                return Err(
                                                    "require: expected a file path".to_string()
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                            return Ok(Value::Void);
                        }
                        "provide" => return Ok(Value::Void),
                        _ => {}
                    }
                }
                let function = self.eval(&items[0], env)?;
                let mut args = Vec::with_capacity(items.len() - 1);
                for item in &items[1..] {
                    args.push(self.eval(item, env)?);
                }
                self.apply(function, args)
            }
            other => Ok(other.clone()),
        }
    }

    fn apply(&mut self, function: Value, args: Vec<Value>) -> Result<Value, String> {
        match function {
            Value::Builtin(name) => self.call_builtin(name, &args),
            Value::Lambda(lambda) => {
                if args.len() < lambda.params.len()
                    || (lambda.rest.is_none() && args.len() > lambda.params.len())
                {
                    return Err(format!(
                        "procedure application: expected {} argument{}, given {}",
                        lambda.params.len(),
                        if lambda.params.len() == 1 { "" } else { "s" },
                        args.len()
                    ));
                }
                let child = self.child(lambda.env);
                for (name, value) in lambda.params.iter().zip(args.iter()) {
                    self.define(child, name, value.clone());
                }
                if let Some(rest) = &lambda.rest {
                    self.define(
                        child,
                        rest,
                        Value::List(args[lambda.params.len()..].to_vec()),
                    );
                }
                let mut result = Value::Void;
                for body in &lambda.body {
                    result = self.eval(body, child)?;
                }
                Ok(result)
            }
            other => Err(format!("application: not a procedure: {other}")),
        }
    }

    fn call_builtin(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        match name {
            "+" => {
                let mut int_sum: i64 = 0;
                let mut float_sum: f64 = 0.0;
                let mut is_float = false;
                for arg in args {
                    match arg {
                        Value::Int(n) => {
                            int_sum += *n;
                            float_sum += *n as f64;
                        }
                        Value::Float(x) => {
                            is_float = true;
                            float_sum += *x;
                        }
                        other => {
                            return Err(format!(
                                "+: contract violation: expected number, got {other}"
                            ))
                        }
                    }
                }
                Ok(if is_float {
                    Value::Float(float_sum)
                } else {
                    Value::Int(int_sum)
                })
            }
            "-" => {
                if args.is_empty() {
                    return Err("-: arity mismatch; expected at least 1 argument".to_string());
                }
                let first = as_f64(&args[0])?;
                let mut acc = if args.len() == 1 { -first } else { first };
                for arg in &args[1..] {
                    acc -= as_f64(arg)?;
                }
                Ok(numeric_result(args, acc))
            }
            "*" => {
                let mut int_product: i64 = 1;
                let mut float_product: f64 = 1.0;
                let mut is_float = false;
                for arg in args {
                    match arg {
                        Value::Int(n) => {
                            int_product *= *n;
                            float_product *= *n as f64;
                        }
                        Value::Float(x) => {
                            is_float = true;
                            float_product *= *x;
                        }
                        other => {
                            return Err(format!(
                                "*: contract violation: expected number, got {other}"
                            ))
                        }
                    }
                }
                Ok(if is_float {
                    Value::Float(float_product)
                } else {
                    Value::Int(int_product)
                })
            }
            "/" => {
                if args.is_empty() {
                    return Err("/: arity mismatch; expected at least 1 argument".to_string());
                }
                let mut acc = as_f64(&args[0])?;
                if args.len() == 1 {
                    if acc == 0.0 {
                        return Err("/: division by zero".to_string());
                    }
                    acc = 1.0 / acc;
                } else {
                    for arg in &args[1..] {
                        let divisor = as_f64(arg)?;
                        if divisor == 0.0 {
                            return Err("/: division by zero".to_string());
                        }
                        acc /= divisor;
                    }
                }
                Ok(numeric_result(args, acc))
            }
            "=" | "<" | ">" | "<=" | ">=" => {
                let mut holds = true;
                for pair in args.windows(2) {
                    let left = &pair[0];
                    let right = &pair[1];
                    let ordering = match (left, right) {
                        (Value::Int(a), Value::Int(b)) => a.partial_cmp(b),
                        _ => as_f64(left)?.partial_cmp(&as_f64(right)?),
                    };
                    let ordering = match ordering {
                        Some(o) => o,
                        None => {
                            return Err(format!(
                                "{name}: contract violation: expected number"
                            ))
                        }
                    };
                    holds &= match name {
                        "=" => ordering == Ordering::Equal,
                        "<" => ordering == Ordering::Less,
                        ">" => ordering == Ordering::Greater,
                        "<=" => ordering != Ordering::Greater,
                        ">=" => ordering != Ordering::Less,
                        _ => unreachable!(),
                    };
                }
                Ok(Value::Bool(holds))
            }
            "not" => {
                expect_args("not", args, 1)?;
                Ok(Value::Bool(!truthy(&args[0])))
            }
            "equal?" => {
                expect_args("equal?", args, 2)?;
                Ok(Value::Bool(equal(&args[0], &args[1])))
            }
            "list" => Ok(Value::List(args.to_vec())),
            "cons" => {
                expect_args("cons", args, 2)?;
                match &args[1] {
                    Value::List(rest) => {
                        let mut items = Vec::with_capacity(rest.len() + 1);
                        items.push(args[0].clone());
                        items.extend(rest.iter().cloned());
                        Ok(Value::List(items))
                    }
                    other => Err(format!(
                        "cons: contract violation: expected a list, got {other}"
                    )),
                }
            }
            "car" => {
                expect_args("car", args, 1)?;
                match &args[0] {
                    Value::List(items) if !items.is_empty() => Ok(items[0].clone()),
                    other => Err(format!(
                        "car: contract violation: expected a pair, got {other}"
                    )),
                }
            }
            "cdr" => {
                expect_args("cdr", args, 1)?;
                match &args[0] {
                    Value::List(items) if !items.is_empty() => {
                        Ok(Value::List(items[1..].to_vec()))
                    }
                    other => Err(format!(
                        "cdr: contract violation: expected a pair, got {other}"
                    )),
                }
            }
            "null?" => {
                expect_args("null?", args, 1)?;
                Ok(Value::Bool(
                    matches!(&args[0], Value::List(items) if items.is_empty()),
                ))
            }
            "pair?" => {
                expect_args("pair?", args, 1)?;
                Ok(Value::Bool(
                    matches!(&args[0], Value::List(items) if !items.is_empty()),
                ))
            }
            "list?" => {
                expect_args("list?", args, 1)?;
                Ok(Value::Bool(matches!(&args[0], Value::List(_))))
            }
            "length" => {
                expect_args("length", args, 1)?;
                match &args[0] {
                    Value::List(items) => Ok(Value::Int(items.len() as i64)),
                    other => Err(format!(
                        "length: contract violation: expected a list, got {other}"
                    )),
                }
            }
            "append" => {
                let mut out = Vec::new();
                for arg in args {
                    match arg {
                        Value::List(items) => out.extend(items.iter().cloned()),
                        other => {
                            return Err(format!(
                                "append: contract violation: expected a list, got {other}"
                            ))
                        }
                    }
                }
                Ok(Value::List(out))
            }
            "reverse" => {
                expect_args("reverse", args, 1)?;
                match &args[0] {
                    Value::List(items) => {
                        let mut items = items.clone();
                        items.reverse();
                        Ok(Value::List(items))
                    }
                    other => Err(format!(
                        "reverse: contract violation: expected a list, got {other}"
                    )),
                }
            }
            "list-ref" => {
                expect_args("list-ref", args, 2)?;
                let index = as_i64(&args[1])?;
                match &args[0] {
                    Value::List(items) => {
                        if index < 0 || index as usize >= items.len() {
                            Err(format!("list-ref: index reaches a non-pair: {index}"))
                        } else {
                            Ok(items[index as usize].clone())
                        }
                    }
                    other => Err(format!(
                        "list-ref: contract violation: expected a list, got {other}"
                    )),
                }
            }
            "apply" => {
                if args.len() < 2 {
                    return Err(
                        "apply: arity mismatch; expected at least 2 arguments".to_string()
                    );
                }
                let function = args[0].clone();
                let mut call_args = Vec::new();
                if let Some((last, init)) = args[1..].split_last() {
                    call_args.extend(init.iter().cloned());
                    match last {
                        Value::List(items) => call_args.extend(items.iter().cloned()),
                        other => {
                            return Err(format!(
                                "apply: contract violation: expected a list, got {other}"
                            ))
                        }
                    }
                }
                self.apply(function, call_args)
            }
            "map" => {
                if args.len() < 2 {
                    return Err("map: arity mismatch; expected at least 2 arguments".to_string());
                }
                let function = args[0].clone();
                let mut lists = Vec::with_capacity(args.len() - 1);
                for arg in &args[1..] {
                    match arg {
                        Value::List(items) => lists.push(items),
                        other => {
                            return Err(format!(
                                "map: contract violation: expected a list, got {other}"
                            ))
                        }
                    }
                }
                let length = lists.iter().map(|l| l.len()).min().unwrap_or(0);
                let mut out = Vec::with_capacity(length);
                for i in 0..length {
                    let call_args: Vec<Value> = lists.iter().map(|l| l[i].clone()).collect();
                    out.push(self.apply(function.clone(), call_args)?);
                }
                Ok(Value::List(out))
            }
            "for-each" => {
                if args.len() < 2 {
                    return Err(
                        "for-each: arity mismatch; expected at least 2 arguments".to_string()
                    );
                }
                let function = args[0].clone();
                let mut lists = Vec::with_capacity(args.len() - 1);
                for arg in &args[1..] {
                    match arg {
                        Value::List(items) => lists.push(items),
                        other => {
                            return Err(format!(
                                "for-each: contract violation: expected a list, got {other}"
                            ))
                        }
                    }
                }
                let length = lists.iter().map(|l| l.len()).min().unwrap_or(0);
                for i in 0..length {
                    let call_args: Vec<Value> = lists.iter().map(|l| l[i].clone()).collect();
                    self.apply(function.clone(), call_args)?;
                }
                Ok(Value::Void)
            }
            "string-append" => {
                let mut out = String::new();
                for arg in args {
                    out.push_str(as_str(arg)?);
                }
                Ok(Value::Str(out))
            }
            "string=?" => {
                if args.len() < 2 {
                    return Ok(Value::Bool(true));
                }
                let first = as_str(&args[0])?;
                for arg in &args[1..] {
                    if first != as_str(arg)? {
                        return Ok(Value::Bool(false));
                    }
                }
                Ok(Value::Bool(true))
            }
            "string-prefix?" => {
                expect_args("string-prefix?", args, 2)?;
                Ok(Value::Bool(
                    as_str(&args[0])?.starts_with(as_str(&args[1])?),
                ))
            }
            "string-trim" => {
                if args.is_empty() || args.len() > 2 {
                    return Err(
                        "string-trim: arity mismatch; expected 1 or 2 arguments".to_string()
                    );
                }
                let text = as_str(&args[0])?;
                match args.get(1) {
                    Some(sep) => {
                        let sep = as_str(sep)?;
                        Ok(Value::Str(
                            text.trim_matches(|c| sep.contains(c)).to_string(),
                        ))
                    }
                    None => Ok(Value::Str(text.trim().to_string())),
                }
            }
            "string-length" => {
                expect_args("string-length", args, 1)?;
                Ok(Value::Int(as_str(&args[0])?.chars().count() as i64))
            }
            "substring" => {
                if args.len() < 2 || args.len() > 3 {
                    return Err(
                        "substring: arity mismatch; expected 2 or 3 arguments".to_string()
                    );
                }
                let chars: Vec<char> = as_str(&args[0])?.chars().collect();
                let start = as_i64(&args[1])?;
                let end = if args.len() == 3 {
                    as_i64(&args[2])?
                } else {
                    chars.len() as i64
                };
                if start < 0 || end < start || end as usize > chars.len() {
                    return Err(format!("substring: indexes out of range: {start} {end}"));
                }
                Ok(Value::Str(
                    chars[start as usize..end as usize].iter().collect(),
                ))
            }
            "string->number" => {
                expect_args("string->number", args, 1)?;
                let text = as_str(&args[0])?;
                if let Ok(n) = text.parse::<i64>() {
                    Ok(Value::Int(n))
                } else if let Ok(x) = text.parse::<f64>() {
                    Ok(Value::Float(x))
                } else {
                    Ok(Value::Bool(false))
                }
            }
            "number->string" => {
                expect_args("number->string", args, 1)?;
                match &args[0] {
                    Value::Int(n) => Ok(Value::Str(n.to_string())),
                    Value::Float(x) => Ok(Value::Str(x.to_string())),
                    other => Err(format!(
                        "number->string: contract violation: expected a number, got {other}"
                    )),
                }
            }
            "string->symbol" => {
                expect_args("string->symbol", args, 1)?;
                Ok(Value::Sym(as_str(&args[0])?.to_string()))
            }
            "symbol->string" => {
                expect_args("symbol->string", args, 1)?;
                match &args[0] {
                    Value::Sym(s) => Ok(Value::Str(s.clone())),
                    other => Err(format!(
                        "symbol->string: contract violation: expected a symbol, got {other}"
                    )),
                }
            }
            "display" => {
                expect_args("display", args, 1)?;
                print!("{}", args[0].display());
                Ok(Value::Void)
            }
            "newline" => {
                println!();
                Ok(Value::Void)
            }
            "printf" => {
                if args.is_empty() {
                    return Err(
                        "printf: arity mismatch; expected at least 1 argument".to_string()
                    );
                }
                let text = format_racket(as_str(&args[0])?, &args[1..])?;
                print!("{text}");
                Ok(Value::Void)
            }
            "print" | "write" => {
                expect_args(name, args, 1)?;
                print!("{}", args[0]);
                Ok(Value::Void)
            }
            "void" => Ok(Value::Void),
            "error" => {
                let message = args
                    .iter()
                    .map(|a| a.display())
                    .collect::<Vec<_>>()
                    .join(" ");
                Err(if message.is_empty() {
                    "error".to_string()
                } else {
                    message
                })
            }
            "path->string" | "string->path" => {
                expect_args(name, args, 1)?;
                Ok(Value::Str(as_str(&args[0])?.to_string()))
            }
            "path->complete-path" => {
                expect_args("path->complete-path", args, 1)?;
                let path = as_str(&args[0])?;
                let complete = if std::path::Path::new(path).is_absolute() {
                    std::path::PathBuf::from(path)
                } else {
                    std::env::current_dir()
                        .map_err(|e| e.to_string())?
                        .join(path)
                };
                Ok(Value::Str(complete.to_string_lossy().into_owned()))
            }
            "file-exists?" => {
                expect_args("file-exists?", args, 1)?;
                Ok(Value::Bool(fs::metadata(as_str(&args[0])?).is_ok()))
            }
            other => Err(format!("unbound builtin: {other}")),
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn truthy(value: &Value) -> bool {
    !matches!(value, Value::Bool(false))
}

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Void, Value::Void) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Int(x), Value::Float(y)) | (Value::Float(y), Value::Int(x)) => {
            *x as f64 == *y
        }
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Sym(x), Value::Sym(y)) => x == y,
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(a, b)| equal(a, b))
        }
        _ => false,
    }
}

fn parse_params(params: &[Value]) -> Result<(Vec<String>, Option<String>), String> {
    let mut names = Vec::new();
    let mut index = 0;
    while index < params.len() {
        match &params[index] {
            Value::Sym(s) if s == "." => {
                let rest = match params.get(index + 1) {
                    Some(Value::Sym(r)) => r.clone(),
                    _ => return Err("lambda: bad parameter list".to_string()),
                };
                if index + 2 != params.len() {
                    return Err("lambda: bad parameter list".to_string());
                }
                return Ok((names, Some(rest)));
            }
            Value::Sym(s) => names.push(s.clone()),
            _ => return Err("lambda: expected a parameter name".to_string()),
        }
        index += 1;
    }
    Ok((names, None))
}

fn expect_args(name: &str, args: &[Value], expected: usize) -> Result<(), String> {
    if args.len() == expected {
        Ok(())
    } else {
        Err(format!(
            "{name}: arity mismatch; expected {expected} argument{}, given {}",
            if expected == 1 { "" } else { "s" },
            args.len()
        ))
    }
}

fn as_f64(value: &Value) -> Result<f64, String> {
    match value {
        Value::Int(n) => Ok(*n as f64),
        Value::Float(x) => Ok(*x),
        other => Err(format!(
            "contract violation: expected a number, got {other}"
        )),
    }
}

fn as_i64(value: &Value) -> Result<i64, String> {
    match value {
        Value::Int(n) => Ok(*n),
        Value::Float(x) => Ok(*x as i64),
        other => Err(format!(
            "contract violation: expected an integer, got {other}"
        )),
    }
}

fn as_str(value: &Value) -> Result<&str, String> {
    match value {
        Value::Str(s) => Ok(s),
        other => Err(format!(
            "contract violation: expected a string, got {other}"
        )),
    }
}

/// Keep exact arithmetic exact when every argument was an integer and the
/// result has no fractional part.
fn numeric_result(args: &[Value], value: f64) -> Value {
    if args.iter().all(|a| matches!(a, Value::Int(_))) && value.fract() == 0.0 {
        Value::Int(value as i64)
    } else {
        Value::Float(value)
    }
}

fn format_racket(format: &str, args: &[Value]) -> Result<String, String> {
    let mut out = String::new();
    let mut chars = format.chars();
    let mut index = 0;
    while let Some(c) = chars.next() {
        if c != '~' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('a') => {
                let arg = args
                    .get(index)
                    .ok_or_else(|| "printf: not enough arguments for format string".to_string())?;
                index += 1;
                out.push_str(&arg.display());
            }
            Some('s') | Some('v') => {
                let arg = args
                    .get(index)
                    .ok_or_else(|| "printf: not enough arguments for format string".to_string())?;
                index += 1;
                out.push_str(&arg.to_string());
            }
            Some('n') | Some('%') => out.push('\n'),
            Some('~') => out.push('~'),
            Some(other) => {
                out.push('~');
                out.push(other);
            }
            None => out.push('~'),
        }
    }
    Ok(out)
}

fn pretty(value: &Value) -> String {
    let flat = value.to_string();
    if flat.len() <= 80 || !matches!(value, Value::List(items) if !items.is_empty()) {
        return flat;
    }
    let mut out = String::new();
    pretty_into(value, 0, &mut out);
    out
}

fn pretty_into(value: &Value, indent: usize, out: &mut String) {
    match value {
        Value::List(items) if !items.is_empty() => {
            let flat = value.to_string();
            if indent + flat.len() <= 80 {
                out.push_str(&flat);
                return;
            }
            out.push('(');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push('\n');
                    for _ in 0..indent + 1 {
                        out.push(' ');
                    }
                }
                pretty_into(item, indent + 1, out);
            }
            out.push(')');
        }
        other => out.push_str(&other.to_string()),
    }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

fn main() {
    println!("CyberDeck REPL. Loading {} core modules...", CORE.len());
    let _ = io::stdout().flush();

    let mut namespace = Namespace::new();
    for module in CORE {
        match namespace.load(module) {
            Ok(()) => println!("  loaded {module}"),
            Err(error) => println!("SKIP {module}: {error}"),
        }
        let _ = io::stdout().flush();
    }

    println!("ready. One expression per line; blank and ; lines ignored.");
    let _ = io::stdout().flush();

    // The loop: reading a line is the only wait, EOF is the only exit.
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => {
                println!("\nbye.");
                let _ = io::stdout().flush();
                break;
            }
            Ok(_) => {}
            Err(error) => {
                println!("ERROR {error}");
                break;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        match namespace.eval_line(trimmed) {
            Ok(Some(value)) => println!("{}", pretty(&value)),
            Ok(None) => {}
            Err(error) => println!("ERROR {error}"),
        }
        let _ = io::stdout().flush();
    }
}
