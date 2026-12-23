//! One job: the module list — which area files belong to the crate.
//!
//! `#[path]` is used on purpose: every area file lives exactly where the tree
//! in the README lists it, so no per-area module file is invented
//! just to make the compiler happy. The reader must be able to find each file
//! by name in the register, and the register stays the source for it.
//!
//! Areas, lowest first. A module may use the ones below it and never the ones
//! above.

#[path = "text/buffer.rs"]
pub mod buffer;

#[path = "text/positions.rs"]
pub mod positions;

#[path = "text/comments.rs"]
pub mod comments;

#[path = "parser/block-registry.rs"]
pub mod block_registry;

#[path = "parser/parser.rs"]
pub mod parser;

// reparse comes before partial: reparse asks partial what a slice cut.
#[path = "parser/reparse.rs"]
pub mod reparse;

#[path = "parser/partial.rs"]
pub mod partial;

#[path = "join/rust-exports.rs"]
pub mod rust_exports;

#[path = "rendering/strip.rs"]
pub mod strip;

#[path = "rendering/plain.rs"]
pub mod plain;

#[path = "rendering/rich.rs"]
pub mod rich;

// numbering comes after parser: it walks the tree the parser built.
#[path = "model/numbering.rs"]
pub mod numbering;

// progress reads the parser too: its steps are reference blocks.
#[path = "model/progress.rs"]
pub mod model_progress;

// references number the bibliography and cite one entry by name.
#[path = "model/references.rs"]
pub mod model_references;

// list and steps items nest by indentation.
#[path = "model/nested-items.rs"]
pub mod model_nested_items;

// track files read a track from disk and follow its includes and chains.
#[path = "machine/track-files.rs"]
pub mod machine_track_files;

#[path = "database/record.rs"]
pub mod database_record;

#[path = "database/store.rs"]
pub mod database_store;

#[path = "database/file-format.rs"]
pub mod database_file_format;

#[path = "database/index-files.rs"]
pub mod database_index_files;

#[path = "database/index-blocks.rs"]
pub mod database_index_blocks;

#[path = "database/index-todos.rs"]
pub mod database_index_todos;

#[path = "database/index-tags.rs"]
pub mod database_index_tags;

#[path = "database/index-links.rs"]
pub mod database_index_links;

#[path = "database/index-layouts.rs"]
pub mod database_index_layouts;

#[path = "database/index-marks.rs"]
pub mod database_index_marks;

#[path = "database/index-tracks.rs"]
pub mod database_index_tracks;

#[path = "database/index-references.rs"]
pub mod database_index_references;

#[path = "database/index-names.rs"]
pub mod database_index_names;

#[path = "database/index-folder.rs"]
pub mod database_index_folder;

#[path = "dashboard/mod.rs"]
pub mod dashboard;

// The tree groups below mirror the folders the README lists, so a `use` inside
// one file keeps the path it was written with (`crate::data::json`, ...).

pub mod data {
    #[path = "json.rs"]
    pub mod json;

    #[path = "run-text.rs"]
    pub mod run_text;

    #[path = "table.rs"]
    pub mod table;

    #[path = "table-html.rs"]
    pub mod table_html;

    #[path = "table-latex.rs"]
    pub mod table_latex;
}

pub mod diagnostics {
    #[path = "collect.rs"]
    pub mod collect;

    #[path = "report.rs"]
    pub mod report;
}

pub mod elements {
    #[path = "dispatch.rs"]
    pub mod dispatch;

    #[path = "literals.rs"]
    pub mod literals;

    #[path = "register.rs"]
    pub mod register;
}

// `dispatch` reaches these by their short names.
pub use elements::{dispatch as element_dispatch, literals, register};

pub mod entry {
    #[path = "dispatch.rs"]
    pub mod dispatch;

    #[path = "cli.rs"]
    pub mod cli;

    #[path = "mcp.rs"]
    pub mod mcp;
}

pub mod errors {
    #[path = "err.rs"]
    pub mod err;

    #[path = "raise.rs"]
    pub mod raise;

    #[path = "render.rs"]
    pub mod render;
}

pub mod filetypes {
    #[path = "filetypes.rs"]
    pub mod filetypes;

    #[path = "make-live.rs"]
    pub mod make_live;

    #[path = "type.rs"]
    pub mod r#type;

    pub mod types {
        #[path = "_base.rs"]
        pub mod _base;

        #[path = "ai.rs"]
        pub mod ai;

        pub mod book {
            #[path = "blocks.rs"]
            pub mod blocks;

            #[path = "type.rs"]
            pub mod r#type;
        }

        #[path = "dashboard.rs"]
        pub mod dashboard;

        #[path = "decision.rs"]
        pub mod decision;

        #[path = "default.rs"]
        pub mod default;

        #[path = "journal.rs"]
        pub mod journal;

        #[path = "module.rs"]
        pub mod module;

        #[path = "note.rs"]
        pub mod note;

        #[path = "package.rs"]
        pub mod package;

        #[path = "plan.rs"]
        pub mod plan;

        #[path = "research.rs"]
        pub mod research;

        #[path = "todo.rs"]
        pub mod todo;

        #[path = "track.rs"]
        pub mod track;
    }
}

pub mod generation {
    #[path = "plan.rs"]
    pub mod plan;

    #[path = "write.rs"]
    pub mod write;
}

pub mod literate {
    #[path = "chunks.rs"]
    pub mod chunks;

    #[path = "scan.rs"]
    pub mod scan;

    #[path = "skip-journal.rs"]
    pub mod skip_journal;

    #[path = "targets.rs"]
    pub mod targets;
}

pub mod machine {
    #[path = "cancel.rs"]
    pub mod cancel;

    #[path = "directories.rs"]
    pub mod directories;

    #[path = "locks.rs"]
    pub mod locks;
}

pub mod model {
    #[path = "addressing.rs"]
    pub mod addressing;

    #[path = "nodes.rs"]
    pub mod nodes;

    #[path = "orchestration.rs"]
    pub mod orchestration;

    #[path = "outline.rs"]
    pub mod outline;

    #[path = "properties.rs"]
    pub mod properties;
}

pub mod orchestration {
    #[path = "field.rs"]
    pub mod field;

    #[path = "agent.rs"]
    pub mod agent;

    #[path = "task.rs"]
    pub mod task;

    #[path = "session.rs"]
    pub mod session;

    #[path = "state.rs"]
    pub mod state;

    #[path = "document.rs"]
    pub mod document;
}

pub mod narration {
    #[path = "events.rs"]
    pub mod events;

    #[path = "narration.rs"]
    pub mod narration;

    #[path = "print-console.rs"]
    pub mod print_console;

    #[path = "wait-door.rs"]
    pub mod wait_door;
}

// `narration` and its printer are also reached by their short names.
pub use narration::{events, print_console};

pub mod rendering {
    #[path = "boxview.rs"]
    pub mod boxview;

    #[path = "contract-files.rs"]
    pub mod contract_files;

    #[path = "edition.rs"]
    pub mod edition;

    #[path = "style.rs"]
    pub mod style;

    #[path = "view.rs"]
    pub mod view;
}

// `boxview`, `style` and the contract rows are reached by their short names.
pub use rendering::{boxview, contract_files, style};

pub mod security {
    #[path = "refuse.rs"]
    pub mod refuse;

    #[path = "security.rs"]
    pub mod security;

    #[path = "shapes.rs"]
    pub mod shapes;
}

pub mod surface {
    #[path = "answers.rs"]
    pub mod answers;

    #[path = "notices.rs"]
    pub mod notices;

    #[path = "surface.rs"]
    pub mod surface;
}
