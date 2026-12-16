//! The console-style mux interface: bar, menu, box and the state that ties
//! them together.
//!
//! The models live here so that the server can draw them and the client can
//! feed them keys, without either side depending on a plugin.

pub mod mux_bar;
pub mod mux_box;
pub mod mux_menu;
pub mod state;

pub use mux_bar::{
    BarModel, Clock, KeyHint, Prompt, TabEntry, BAR_ORDER, BAR_PLACES, DAY_NAMES, MONTH_NAMES,
};
pub use mux_box::{
    body_line, box_bottom, box_pad, boxed, char_len, edge_line, join_edge, rule_line, titled_top,
    truncate,
};
pub use mux_menu::{
    action_label, enter_key, group_of, group_rank, key_name, menu_box, menu_cells, menu_table,
    mode_label, mode_name, prefix_of, reachable_modes, CommandGroup, MenuEntry, MenuModel,
    MenuNode, ModeSwitch, MENU_GROUP_ORDER,
};
pub use state::{Bar, KeyOutcome, MenuState, MuxApp, MuxChrome, MuxRole};
