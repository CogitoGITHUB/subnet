//! The console-style mux interface: bar, menu, box and the state that ties
//! them together.
//!
//! The models live here so that the server can draw them and the client can
//! feed them keys, without either side depending on a plugin.

pub mod agent_mail;
pub mod agent_state;
pub mod grants;
pub mod inbox;
pub mod layouts;
pub mod mux_bar;
pub mod mux_box;
pub mod mux_menu;
pub mod rail;
pub mod state;
pub mod worktree;

pub use mux_bar::{
    BarModel, Clock, KeyHint, Prompt, TabEntry, BAR_ORDER, BAR_PLACES, DAY_NAMES, MONTH_NAMES,
};
pub use mux_box::{
    body_line, body_row, box_bottom, box_pad, box_rows, boxed, char_len, edge_line, join_edge,
    layout_box, rule_line, titled_top, truncate, Row, RowRole,
};
pub use mux_menu::{
    action_label, classify, enter_key, group_of, group_rank, key_name, menu_box, menu_cells,
    menu_rows, menu_table, menu_table_rows, mode_label, mode_name, prefix_of, reachable_modes,
    CommandGroup, MenuEntry, MenuModel, MenuNode, ModeSwitch, MENU_GROUP_ORDER,
};
pub use state::{Bar, KeyOutcome, MenuState, MuxApp, MuxChrome, MuxRole};
