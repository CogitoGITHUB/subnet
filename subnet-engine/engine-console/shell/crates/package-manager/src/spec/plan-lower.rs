//! plan-lower.rs -- turns package-plans into action lists in stage order
//! and renders them as stable text. It must not derive, hash or judge
//! spec conflicts.

use std::collections::HashSet;

use crate::errors::error_type::{Category, StateError};
use crate::security::security::{install_mode_allowed, security_rule_id, RULE_INSTALL_MODE};
use crate::spec::plan_actions::{
    Action, CheckAction, ClearIncompleteAction, ExportAction, ExtractAction, FetchAction,
    InstallFileAction, MarkIncompleteAction, PackagePlan, Plan, RemovePathAction, RunStepAction,
    SetCurrentAction, SymlinkAction, WriteFileAction,
};
use crate::spec::spec::{BuildArg, BuildStep, InstallArg, InstallForm};

// ---------------------------------------------------------------------------
// Lowering (E-06: package plan -> actions in stage order)
//
// Per package: fetch, export, mark-incomplete, build steps, install
// actions, check (only when the plan has a check form), clear-incomplete,
// set-current. Check runs after placement and before the marker is
// cleared (D-028). Dirs arrive as strings (layout is the caller's
// knowledge: D-023 store dirs, D-029 scope roots); lowering itself is pure.
// run-step argv is the step name plus the flattened string args, except
// for run steps, whose argv is the command as written: prepending "run"
// made every run step look for an executable named "run", so no run
// step could ever perform (E-08 tightening, found by the first real
// state-apply run).

/// Lowers one closed-vocabulary build step to a run-step action.
pub fn lower_one_step(step: &BuildStep, staging: &str) -> Action {
    let mut strings: Vec<String> = Vec::new();
    for arg in step.args() {
        match arg {
            // `#:argv`, `#:command`, `#:url` ... name the value that
            // follows; the executor wants the value only.
            BuildArg::Str(s) if s.starts_with("#:") => {}
            BuildArg::Str(s) => strings.push(s.clone()),
            BuildArg::List(items) => {
                for item in items {
                    if let BuildArg::Str(s) = item {
                        strings.push(s.clone());
                    }
                }
            }
        }
    }

    let name = step.name().to_string();
    let argv = if step.name() == "run" {
        strings
    } else {
        let mut argv = Vec::with_capacity(strings.len() + 1);
        argv.push(name.clone());
        argv.extend(strings);
        argv
    };

    Action::RunStep(RunStepAction {
        name,
        argv,
        cwd: staging.to_string(),
    })
}

fn install_arg_str(arg: &InstallArg) -> &str {
    match arg {
        InstallArg::Str(s) => s,
        InstallArg::Num(_) => panic!("expected a string install argument"),
    }
}

fn install_arg_num(arg: &InstallArg) -> u32 {
    match arg {
        InstallArg::Num(n) => *n,
        InstallArg::Str(_) => panic!("expected a numeric install argument"),
    }
}

fn install_form_repr(form: &InstallForm) -> String {
    let mut out = String::from("(");
    out.push_str(&form.kind);
    for arg in &form.args {
        out.push(' ');
        match arg {
            InstallArg::Str(s) => out.push_str(&format!("{s:?}")),
            InstallArg::Num(n) => out.push_str(&n.to_string()),
        }
    }
    out.push(')');
    out
}

/// Lowers one install form, returning the action it produced (if any) and
/// the mode state for the forms after it. SPEC-NEUTRAL section 3: bin and
/// libexec default to 755, the rest to 644, until a `(mode ...)` form says
/// otherwise (E-12b: the first real build caught bin at 644).
pub fn lower_one_install(
    form: &InstallForm,
    staging: &str,
    versioned: &str,
    mode: Option<u32>,
) -> Result<(Option<Action>, Option<u32>), StateError> {
    let kind = form.kind.as_str();
    let args = &form.args;
    let kind_default = |k: &str| if k == "bin" || k == "libexec" { 0o755 } else { 0o644 };

    match kind {
        "bin" | "lib" | "include" | "share" | "man" | "libexec" => {
            let rels: Vec<&String> = args
                .iter()
                .filter_map(|arg| match arg {
                    InstallArg::Str(s) => Some(s),
                    InstallArg::Num(_) => None,
                })
                .collect();
            let dst = if rels.len() >= 2 { &rels[1] } else { &rels[0] };
            let action = Action::InstallFile(InstallFileAction {
                src: format!("{}/{}", staging, rels[0]),
                dest: format!("{}/{}", versioned, dst),
                mode: mode.unwrap_or_else(|| kind_default(kind)),
            });
            Ok((Some(action), mode))
        }
        "copy-tree" => {
            let action = Action::InstallFile(InstallFileAction {
                src: format!("{}/{}", staging, install_arg_str(&args[0])),
                dest: format!("{}/{}", versioned, install_arg_str(&args[1])),
                mode: 0o755,
            });
            Ok((Some(action), mode))
        }
        "symlink" => {
            let action = Action::Symlink(SymlinkAction {
                link: format!("{}/{}", versioned, install_arg_str(&args[1])),
                target: format!("{}/{}", versioned, install_arg_str(&args[0])),
            });
            Ok((Some(action), mode))
        }
        "mode" => {
            // S-01: a requested mode outside 755 and 644 refuses here, at
            // the lowering step, rather than being widened or narrowed
            // downstream. install_mode_allowed is the same rule the spec
            // reader enforces, so both refuse by one name (S2-03) and the
            // fields carry it.
            let want = install_arg_num(&args[1]);
            if !install_mode_allowed(want) {
                return Err(StateError::state(
                    Category::Spec,
                    "lower-package-plan",
                    "install mode refused",
                )
                .with_fields(vec![
                    ("mode".to_string(), want.to_string()),
                    (
                        "rule".to_string(),
                        security_rule_id(&RULE_INSTALL_MODE).to_string(),
                    ),
                ])
                .with_hint("state writes only 755 and 644"));
            }
            Ok((None, Some(want)))
        }
        _ => Err(StateError::state(
            Category::Internal,
            "lower-package-plan",
            "unknown install form",
        )
        .with_fields(vec![("form".to_string(), install_form_repr(form))])),
    }
}

/// Lowers install forms to actions. The check form is skipped (it becomes
/// the one check action); mode forms thread state through the list.
pub fn lower_install_forms(
    forms: &[InstallForm],
    staging: &str,
    versioned: &str,
) -> Result<Vec<Action>, StateError> {
    let mut out: Vec<Action> = Vec::new();
    let mut mode: Option<u32> = None;
    for form in forms {
        if form.kind == "check" {
            continue;
        }
        let (action, next_mode) = lower_one_install(form, staging, versioned, mode)?;
        if let Some(action) = action {
            out.push(action);
        }
        mode = next_mode;
    }
    Ok(out)
}

/// Lowers one package plan to actions in stage order. The url travels
/// beside the plan because plans carry pins (D-007), not locations.
pub fn lower_package_plan(
    pp: &PackagePlan,
    url: &str,
    staging: &str,
    versioned: &str,
    current: &str,
) -> Result<Vec<Action>, StateError> {
    let steps: Vec<Action> = pp
        .steps
        .iter()
        .map(|step| lower_one_step(step, staging))
        .collect();
    let installs = lower_install_forms(pp.install.forms(), staging, versioned)?;
    let check: Vec<Action> = match &pp.check {
        Some(argv) => vec![Action::Check(CheckAction {
            argv: argv.clone(),
            cwd: versioned.to_string(),
        })],
        None => Vec::new(),
    };

    let mut out = vec![
        Action::Fetch(FetchAction {
            url: url.to_string(),
            commit: pp.commit.clone(),
            dest: staging.to_string(),
        }),
        Action::Export(ExportAction {
            package: pp.name.clone(),
            pin: pp.commit.clone(),
            dest: staging.to_string(),
        }),
        Action::MarkIncomplete(MarkIncompleteAction {
            dir: versioned.to_string(),
        }),
    ];
    out.extend(steps);
    out.extend(installs);
    out.extend(check);
    out.push(Action::ClearIncomplete(ClearIncompleteAction {
        dir: versioned.to_string(),
    }));
    out.push(Action::SetCurrent(SetCurrentAction {
        link: current.to_string(),
        target: versioned.to_string(),
    }));
    Ok(out)
}

/// Lowers many package plans to actions. Input order is kept (deps first
/// from derive-plans) and shared identities are emitted once.
pub fn lower_plans(
    pps: &[PackagePlan],
    urls: &[String],
    stagings: &[String],
    versioneds: &[String],
    currents: &[String],
) -> Result<Vec<Action>, StateError> {
    let n = pps.len();
    if urls.len() != n || stagings.len() != n || versioneds.len() != n || currents.len() != n {
        return Err(StateError::state(
            Category::Internal,
            "lower-plans",
            "parallel lists differ",
        )
        .with_fields(vec![
            ("plans".to_string(), n.to_string()),
            ("urls".to_string(), urls.len().to_string()),
        ]));
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Action> = Vec::new();
    for (i, pp) in pps.iter().enumerate() {
        let identity = crate::spec::plan_hash::package_plan_identity(pp);
        if !seen.insert(identity) {
            continue;
        }
        out.extend(lower_package_plan(
            pp,
            &urls[i],
            &stagings[i],
            &versioneds[i],
            &currents[i],
        )?);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Rendering (stable text for dry-run output and golden files)

/// Renders a package plan as stable multi-line text for goldens.
pub fn package_plan_to_text(pp: &PackagePlan) -> String {
    [
        format!(
            "package {} {} slot {} commit {}",
            pp.name,
            pp.version,
            pp.slot,
            pp.commit
        ),
        format!(
            "flags: {}",
            pp.flags
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        format!("deps: {}", pp.deps.join(", ")),
        format!(
            "steps: {}",
            pp.steps
                .iter()
                .map(|step| step.name().to_string())
                .collect::<Vec<_>>()
                .join(" ")
        ),
        format!("install: {}", pp.install.target().as_str()),
        format!(
            "check: {}",
            if pp.check.is_some() { "present" } else { "absent" }
        ),
        format!("input-hash: {}", pp.input_hash),
    ]
    .join("\n")
}

/// Renders one action as a single line.
pub fn action_to_line(action: &Action) -> String {
    match action {
        Action::Fetch(action) => {
            format!("fetch {} @ {} -> {}", action.url, action.commit, action.dest)
        }
        Action::Extract(action) => format!("extract {} -> {}", action.src, action.dest),
        Action::RunStep(action) => {
            format!(
                "run-step {} [{}] in {}",
                action.name,
                action.argv.join(" "),
                action.cwd
            )
        }
        Action::InstallFile(action) => {
            format!(
                "install-file {} -> {} mode {:o}",
                action.src, action.dest, action.mode
            )
        }
        Action::WriteFile(action) => {
            format!(
                "write-file {} ({} bytes)",
                action.path,
                action.content.chars().count()
            )
        }
        Action::Symlink(action) => format!("symlink {} -> {}", action.link, action.target),
        Action::RemovePath(action) => format!("remove-path {}", action.path),
        Action::Export(action) => {
            format!("export {} @ {} -> {}", action.package, action.pin, action.dest)
        }
        Action::Check(action) => format!("check [{}] in {}", action.argv.join(" "), action.cwd),
        Action::MarkIncomplete(action) => format!("mark-incomplete {}", action.dir),
        Action::ClearIncomplete(action) => format!("clear-incomplete {}", action.dir),
        Action::SetCurrent(action) => {
            format!("set-current {} -> {}", action.link, action.target)
        }
    }
}

/// Renders a plan as one line per action, in order, stable for goldens.
pub fn plan_to_text(plan: &Plan) -> String {
    plan.actions
        .iter()
        .map(action_to_line)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_plan_renders_stable_text() {
        let commit = "a".repeat(40);
        let plan = Plan::from_actions(vec![
            Action::Fetch(FetchAction {
                url: "https://example.org/r.git".to_string(),
                commit: commit.clone(),
                dest: "/tmp/s".to_string(),
            }),
            Action::Export(ExportAction {
                package: "demo".to_string(),
                pin: commit.clone(),
                dest: "/tmp/s".to_string(),
            }),
            Action::Extract(ExtractAction {
                src: "/tmp/s".to_string(),
                dest: "/tmp/stage".to_string(),
            }),
            Action::RunStep(RunStepAction {
                name: "compile".to_string(),
                argv: vec!["make".to_string(), "-j4".to_string()],
                cwd: "/tmp/stage".to_string(),
            }),
            Action::InstallFile(InstallFileAction {
                src: "/tmp/stage/a.el".to_string(),
                dest: "/pkg/a.el".to_string(),
                mode: 0o644,
            }),
            Action::WriteFile(WriteFileAction {
                path: "/pkg/pin".to_string(),
                content: "9edb3f66".to_string(),
            }),
            Action::Symlink(SymlinkAction {
                link: "/pkg/current".to_string(),
                target: "/pkg/1.0".to_string(),
            }),
            Action::RemovePath(RemovePathAction {
                path: "/tmp/stage".to_string(),
            }),
            Action::MarkIncomplete(MarkIncompleteAction {
                dir: "/pkg/1.0".to_string(),
            }),
            Action::Check(CheckAction {
                argv: vec!["bin/demo".to_string(), "--version".to_string()],
                cwd: "/pkg/1.0".to_string(),
            }),
            Action::ClearIncomplete(ClearIncompleteAction {
                dir: "/pkg/1.0".to_string(),
            }),
            Action::SetCurrent(SetCurrentAction {
                link: "/pkg/current".to_string(),
                target: "/pkg/1.0".to_string(),
            }),
        ]);

        let expected = [
            format!("fetch https://example.org/r.git @ {commit} -> /tmp/s"),
            format!("export demo @ {commit} -> /tmp/s"),
            "extract /tmp/s -> /tmp/stage".to_string(),
            "run-step compile [make -j4] in /tmp/stage".to_string(),
            "install-file /tmp/stage/a.el -> /pkg/a.el mode 644".to_string(),
            "write-file /pkg/pin (8 bytes)".to_string(),
            "symlink /pkg/current -> /pkg/1.0".to_string(),
            "remove-path /tmp/stage".to_string(),
            "mark-incomplete /pkg/1.0".to_string(),
            "check [bin/demo --version] in /pkg/1.0".to_string(),
            "clear-incomplete /pkg/1.0".to_string(),
            "set-current /pkg/current -> /pkg/1.0".to_string(),
        ]
        .join("\n");

        assert_eq!(plan_to_text(&plan), expected);
    }

    #[test]
    fn empty_plan_renders_empty() {
        assert_eq!(plan_to_text(&Plan::from_actions(Vec::new())), "");
    }
}
