# file-tree

The tree file manager of the console, part of the console ecosystem (root
`/root/subnet/subnet-engine`, console instructions in `/root/subnet/AGENTS.md`).
Package `file-tree`, binary `file-tree`, shell function `rt`.


## Layout

- `src/display/areas.rs` owns the geometry. Every `Areas` carries a `Side`
  (`Left` default, `Right`, `Top`, `Bottom`). `Left`/`Right` lay panels out as
  columns, `Top`/`Bottom` as rows (`Bottom` stacks from the bottom up). A new
  panel inherits the side of the existing ones in `Areas::create`, and
  `Areas::resize_all` keeps it.
- One key moves the whole stack: `move_panel <side>` is bound to
  `alt-left/right/up/down` in `src/verb/verb_store.rs` and handled at the app
  level (`CmdResult::MovePanelToSide`). `Side` parses `left|right|top|bottom`
  (also `l|r|t|b`, `west|east|north|south`, `up|down`).
- Focus is the existing active panel; keys go to it, and a click selects the
  panel whose `Areas::box_area` holds the cell (`App::clicked_panel_index`).

## Modes

`src/app/mode.rs`: `Mode::Command` is the shell's *normal* mode and
`Mode::Input` its *edit* mode. The config may spell them `normal`/`edit`
(serde aliases). The mode is shown on each box's bottom edge and before the
input (`N`/`E`).

## Box view

`src/display/box_view.rs` draws the console shell's chrome: rounded
`╭─╮╰╯` for an unfocused panel, thick `┏━┓┗┛` for the focused one, a title on
the top edge and a mode/side label on the bottom. Each panel's box holds its
tree, its status line and its input line; `WIDE_STATUS` is false because the
status no longer spans the other panels.

## Notes

- Do not build on the phone unless asked (`cargo build`, `cargo install` and the
  package manager are long or forbidden here).
- Colour comes only from the console style engine (`src/skin/roles.rs`).
