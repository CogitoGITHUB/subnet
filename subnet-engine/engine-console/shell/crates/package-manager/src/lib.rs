//! package-manager -- the package manager.
//! The `subnet-pm` binary is a thin door onto it.
//!
//! Every source was ported file by file from the Racket tree, keeping its
//! original hyphenated file name. Rust module names cannot hold a hyphen, so
//! each file is declared here under its underscored name with a `#[path]`
//! attribute pointing back at the file. The nested inline modules mirror the
//! directory layout, which keeps paths such as `crate::spec::spec` and
//! `crate::store::lockfile` valid.

pub mod ai {
    #[path = "ai-apply.rs"]
    pub mod ai_apply;
    #[path = "ai-backend.rs"]
    pub mod ai_backend;
    #[path = "ai-command.rs"]
    pub mod ai_command;
    #[path = "ai-draft.rs"]
    pub mod ai_draft;
    #[path = "ai-github.rs"]
    pub mod ai_github;
}

pub mod build {
    #[path = "build-cache.rs"]
    pub mod build_cache;
    #[path = "build-env.rs"]
    pub mod build_env;
    #[path = "build-executor.rs"]
    pub mod build_executor;
    #[path = "build-plan.rs"]
    pub mod build_plan;

    #[path = "build-systems/mod.rs"]
    pub mod build_systems;
}

pub mod entry {
    #[path = "cli.rs"]
    pub mod cli;
    #[path = "dispatch.rs"]
    pub mod dispatch;
    #[path = "doctor-report.rs"]
    pub mod doctor_report;
    #[path = "documents.rs"]
    pub mod documents;
    #[path = "mcp-read-only.rs"]
    pub mod mcp_read_only;
    #[path = "mcp-tools.rs"]
    pub mod mcp_tools;
    #[path = "package-info.rs"]
    pub mod package_info;
}

pub mod errors {
    #[path = "error-type.rs"]
    pub mod error_type;
    #[path = "git-id.rs"]
    pub mod git_id;
    #[path = "package-name.rs"]
    pub mod package_name;
}

pub mod git {
    #[path = "git-commit.rs"]
    pub mod git_commit;
    #[path = "git-env.rs"]
    pub mod git_env;
    #[path = "git-repo.rs"]
    pub mod git_repo;
    #[path = "link-target.rs"]
    pub mod link_target;
    #[path = "vault.rs"]
    pub mod vault;
    #[path = "vault-lock.rs"]
    pub mod vault_lock;
}

pub mod install {
    #[path = "activate.rs"]
    pub mod activate;
    #[path = "apply.rs"]
    pub mod apply;
    #[path = "closure-lock.rs"]
    pub mod closure_lock;
    #[path = "dev-link.rs"]
    pub mod dev_link;
    #[path = "generation.rs"]
    pub mod generation;
    #[path = "install-command.rs"]
    pub mod install_command;
    #[path = "local-perform.rs"]
    pub mod local_perform;
    #[path = "profile-flip.rs"]
    pub mod profile_flip;
    #[path = "profile-gc.rs"]
    pub mod profile_gc;
    #[path = "profile-holds.rs"]
    pub mod profile_holds;
}

pub mod machine {
    #[path = "cancel.rs"]
    pub mod cancel;
    #[path = "cargo-config.rs"]
    pub mod cargo_config;
    #[path = "directories.rs"]
    pub mod directories;
    #[path = "events-dir.rs"]
    pub mod events_dir;
}

pub mod narration {
    #[path = "event-text.rs"]
    pub mod event_text;
    #[path = "narration.rs"]
    pub mod narration;
    #[path = "print-console.rs"]
    pub mod print_console;
}

pub mod process {
    #[path = "cancel-wait.rs"]
    pub mod cancel_wait;
    #[path = "drain.rs"]
    pub mod drain;
    #[path = "kill-tree.rs"]
    pub mod kill_tree;
    #[path = "progress.rs"]
    pub mod progress;
    #[path = "run.rs"]
    pub mod run;
    #[path = "spawn.rs"]
    pub mod spawn;
    #[path = "status-fifo.rs"]
    pub mod status_fifo;
}

pub mod queue {
    #[path = "jobs.rs"]
    pub mod jobs;
    #[path = "journal.rs"]
    pub mod journal;
}

pub mod security {
    #[path = "security.rs"]
    pub mod security;
}

pub mod spec {
    #[path = "console-file.rs"]
    pub mod console_file;
    #[path = "flags.rs"]
    pub mod flags;
    #[path = "plan.rs"]
    pub mod plan;
    #[path = "plan-actions.rs"]
    pub mod plan_actions;
    #[path = "plan-conflicts.rs"]
    pub mod plan_conflicts;
    #[path = "plan-derive.rs"]
    pub mod plan_derive;
    #[path = "plan-hash.rs"]
    pub mod plan_hash;
    #[path = "plan-lower.rs"]
    pub mod plan_lower;
    #[path = "resolve.rs"]
    pub mod resolve;
    #[path = "run-file.rs"]
    pub mod run_file;
    #[path = "spec.rs"]
    pub mod spec;
    #[path = "spec-build-steps.rs"]
    pub mod spec_build_steps;
    #[path = "spec-fields.rs"]
    pub mod spec_fields;
    #[path = "spec-read.rs"]
    pub mod spec_read;
    #[path = "spec-source.rs"]
    pub mod spec_source;
    #[path = "spec-typos.rs"]
    pub mod spec_typos;
    #[path = "version.rs"]
    pub mod version;
}

pub mod store {
    #[path = "content-address.rs"]
    pub mod content_address;
    #[path = "local-source-pin.rs"]
    pub mod local_source_pin;
    #[path = "lockfile.rs"]
    pub mod lockfile;
    #[path = "manifest.rs"]
    pub mod manifest;
    #[path = "query.rs"]
    pub mod query;
    #[path = "source-url-check.rs"]
    pub mod source_url_check;
    #[path = "store.rs"]
    pub mod store;
    #[path = "update.rs"]
    pub mod update;
}

#[path = "../tools/mod.rs"]
pub mod tools;
