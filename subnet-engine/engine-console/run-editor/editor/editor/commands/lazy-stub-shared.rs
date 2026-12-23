//! Rust port of `lazy-stub-shared.rkt`.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::DerefMut;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

/// A command result: `(ok, message)`.
pub type CommandResult = (bool, String);

/// A command procedure taking `session` and `words`.
pub type Command<S> = Rc<RefCell<dyn FnMut(&mut S, &[String]) -> CommandResult>>;

/// The mutable table captured by the stubs and returned to the caller.
pub type Table<S> = Rc<RefCell<HashMap<String, Command<S>>>>;

/// The shared `commands` table.
pub type Commands<S> = HashMap<String, Command<S>>;

/// Identifies the module a value was defined in.
pub trait VariableReference {
    /// Source path of the defining module, when it is known.
    fn module_source(&self) -> Option<&Path>;
}

impl VariableReference for PathBuf {
    fn module_source(&self) -> Option<&Path> {
        Some(self.as_path())
    }
}

impl VariableReference for Path {
    fn module_source(&self) -> Option<&Path> {
        Some(self)
    }
}

impl VariableReference for Option<PathBuf> {
    fn module_source(&self) -> Option<&Path> {
        self.as_deref()
    }
}

impl VariableReference for () {
    fn module_source(&self) -> Option<&Path> {
        None
    }
}

/// Loads a module on demand.
pub trait ModuleLoader {
    fn dynamic_require(&mut self, path: &Path) -> Result<(), String>;
}

impl<F> ModuleLoader for F
where
    F: FnMut(&Path) -> Result<(), String>,
{
    fn dynamic_require(&mut self, path: &Path) -> Result<(), String> {
        self(path)
    }
}

impl ModuleLoader for () {
    fn dynamic_require(&mut self, _path: &Path) -> Result<(), String> {
        Ok(())
    }
}

pub type Loader = Rc<RefCell<dyn ModuleLoader>>;

/// Builds lazy command stubs and registers them in `commands`.
pub fn lazy_layer<S: 'static>(
    vref: &dyn VariableReference,
    file: &str,
    label: &str,
    missing: &str,
    names: &[String],
    commands: &mut Commands<S>,
    loader: Loader,
) -> Table<S> {
    let table: Table<S> = Rc::new(RefCell::new(HashMap::new()));

    let src = vref.module_source();
    let path = src.and_then(|src| {
        // Only the base directory of the source path matters here.
        let base = src.parent()?;
        Some(simplify_path(&base.join(file)))
    });

    for name in names {
        let key = name.clone();
        let lookup = name.clone();
        let label = label.to_owned();
        let missing = missing.to_owned();
        let path = path.clone();
        let table = Rc::clone(&table);
        let loader = Rc::clone(&loader);

        let command: Command<S> = Rc::new(RefCell::new(move |session, words| {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                if let Some(path) = &path {
                    if let Err(message) = loader.borrow_mut().dynamic_require(path) {
                        return (true, format!("{label} failed: {message}"));
                    }
                }

                let f = table.borrow().get(&lookup).cloned();
                match f {
                    Some(f) => {
                        let mut f = f.borrow_mut();
                        f.deref_mut()(session, words)
                    }
                    None => (true, missing.clone()),
                }
            }));

            match outcome {
                Ok(result) => result,
                Err(payload) => (true, format!("{label} failed: {}", panic_message(&*payload))),
            }
        }));

        commands.insert(key, command);
    }

    table
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    result.push(component.as_os_str());
                }
            }
            component => result.push(component.as_os_str()),
        }
    }
    result
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown error".to_owned()
    }
}
