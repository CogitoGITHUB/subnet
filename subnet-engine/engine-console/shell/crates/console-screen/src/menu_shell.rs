//! The shell's own keys menu: one combined menu with no multiplexer entries.
//!
//! The multiplexer's menu lists buffers, panes, tabs, projects and workspaces.
//! The shell screen owns none of those, so this builds the same shape from the
//! bindings that only touch the shell: modes, scrolling, floats, apps and the
//! boxes on screen.

use crate::keymap::{Keymap, kname};
use crate::menu::{self, MenuData, MenuEntry, MenuSection};

/// Layers the shell itself uses.
pub const SHELL_LAYERS: [&str; 4] = ["visual", "write", "find", "ai"];

/// True for a command the shell screen can act on.
pub fn is_shell(command: &str) -> bool {
    const MODES: [&str; 5] = [
        "visual-mode",
        "write-mode",
        "find-mode",
        "ai-mode",
        "menu-or-visual",
    ];
    const KEEP: [&str; 2] = ["copy", "quit"];
    MODES.contains(&command)
        || KEEP.contains(&command)
        || ["scroll-", "page-", "float-", "open-", "ai-"]
            .iter()
            .any(|prefix| command.starts_with(prefix))
}

/// The box keys the shell handles directly, not through the keymap.
fn screen_cells() -> Vec<String> {
    [
        "t h > between boxes",
        "n d > command or output",
        "e > expand box",
        "o > info",
        "s > mark box",
        "c > copy box",
        "D > copy pair",
        "a > copy marked",
        "y > last output",
        "Y > last pair",
        "x > clear input",
        "l > clear history",
        "f > full input",
        "/ > find",
        "? > keys",
        "i > insert",
    ]
    .iter()
    .map(|cell| String::from(*cell))
    .collect()
}

/// The apps the shell knows, with the key each one answers to.
fn app_cells() -> Vec<String> {
    [
        "u > Settings TUI",
        "v > Git TUI",
        "r > SSH manager",
        "p > RMP",
    ]
    .iter()
    .map(|cell| String::from(*cell))
    .collect()
}

fn action_cells() -> Vec<String> {
    [
        "z > jump",
        "Z > add dir",
        "w > web",
        "m > dev mode",
        "M > build all",
        "F > float",
        "P > pin menu",
        "N > notify",
        "E > edit box",
        "j k > git home",
        "q > quit",
    ]
    .iter()
    .map(|cell| String::from(*cell))
    .collect()
}

/// The first-class packages that ship a TUI, and the command that opens each.
/// Show each launch shortcut beside its TUI package.
fn package_cells() -> Vec<String> {
    crate::command_runner::tui_packages()
        .into_iter()
        .map(|(name, command, sequence)| {
            let keys = sequence
                .split_whitespace()
                .map(crate::keymap::kname)
                .collect::<Vec<String>>()
                .join(" ");
            format!("{} > {} ({})", keys, name, command)
        })
        .collect()
}

/// The command entries reachable in `layer` after `pending`, in keymap order.
/// The overlay groups these and the floating picker lists them.
pub fn shell_entries(keymap: &Keymap, layer: &str, pending: &[String]) -> Vec<MenuEntry> {
    keymap
        .following(layer, pending)
        .into_iter()
        .filter(|(binding, _)| is_shell(&binding.command))
        .map(|(binding, rest)| {
            let keys = rest
                .iter()
                .map(|key| kname(key))
                .collect::<Vec<String>>()
                .join(" ");
            MenuEntry::new(&keys, menu::label_of(&binding.command), &binding.command)
        })
        .collect()
}

/// Build the shell-only menu for `layer`, after `pending` keys.
pub fn shell_menu(keymap: &Keymap, layer: &str, pending: &[String], width: usize) -> MenuData {
    let entries = shell_entries(keymap, layer, pending);
    let following: Vec<(String, &str)> = entries
        .iter()
        .map(|entry| (entry.keys.clone(), entry.command.as_str()))
        .collect();
    let key_width = following
        .iter()
        .map(|(keys, _)| keys.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let mut names: Vec<&'static str> = Vec::new();
    for (_, command) in &following {
        let group = menu::group_of(command);
        if !names.contains(&group) {
            names.push(group);
        }
    }
    names.sort_by_key(|group| menu::group_rank(*group));
    let mut sections = Vec::new();
    let mode_keys: [(&str, &str); 4] = [
        ("visual", "escape"),
        ("write", "i"),
        ("find", "/"),
        ("ai", "a"),
    ];
    let mode_rows: Vec<Vec<String>> = SHELL_LAYERS
        .iter()
        .map(|layer| {
            let key = mode_keys
                .iter()
                .find(|(name, _)| name == layer)
                .map(|(_, key)| *key)
                .unwrap_or("-");
            vec![String::from(*layer), String::from(key)]
        })
        .collect();
    sections.push(MenuSection::Table {
        title: String::from("modes · switch to"),
        headers: vec![String::from("mode"), String::from("key")],
        rows: mode_rows,
    });
    let packages = package_cells();
    sections.push(MenuSection::Group {
        title: String::from("packages · open"),
        cells: menu::menu_cells(&packages, width.saturating_sub(8)),
    });
    let apps = app_cells();
    sections.push(MenuSection::Group {
        title: String::from("TUI apps · launch"),
        cells: menu::menu_cells(&apps, width.saturating_sub(8)),
    });
    let screen = screen_cells();
    sections.push(MenuSection::Group {
        title: String::from("boxes · on screen"),
        cells: menu::menu_cells(&screen, width.saturating_sub(8)),
    });
    let actions = action_cells();
    sections.push(MenuSection::Group {
        title: String::from("actions · on screen"),
        cells: menu::menu_cells(&actions, width.saturating_sub(8)),
    });
    for group in names {
        let cells: Vec<String> = following
            .iter()
            .filter(|(_, command)| menu::group_of(command) == group)
            .map(|(keys, command)| {
                format!(
                    "{} > {}",
                    menu::pad(keys, key_width),
                    menu::label_of(command)
                )
            })
            .collect();
        sections.push(MenuSection::Group {
            title: String::from(group),
            cells: menu::menu_cells(&cells, width.saturating_sub(8)),
        });
    }
    let after = if pending.is_empty() {
        String::from("keys")
    } else {
        format!(
            "keys after {}",
            pending
                .iter()
                .map(|key| crate::keymap::kname(key))
                .collect::<Vec<String>>()
                .join(" ")
        )
    };
    MenuData {
        title: format!("shell · {}", after),
        width,
        pinned: false,
        sections,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picker_lists_the_commands_the_overlay_groups() {
        let keymap = crate::keymap::shared();
        let pending = vec![String::from("space")];
        let entries = shell_entries(keymap, "visual", &pending);
        assert!(entries.iter().any(|entry| entry.command == "float-toggle"));
        let data = shell_menu(keymap, "visual", &pending, 200);
        for entry in &entries {
            let label = menu::label_of(&entry.command);
            let shown = data.sections.iter().any(|section| match section {
                MenuSection::Group { cells, .. } => cells
                    .iter()
                    .any(|cell| cell.contains(format!("> {}", label).as_str())),
                MenuSection::Table { .. } => false,
            });
            assert!(shown, "{} is not in the overlay menu", entry.command);
        }
    }
}
