use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

pub type CommandResult = (bool, String);

pub type CommandHandler =
    fn(&mut TabsCommands, &mut Session, &[String]) -> CommandResult;

pub type NameCallback =
    Box<dyn FnMut(&mut TabsCommands, &mut Session, &str) -> CommandResult>;

pub struct NamePrompt {
    pub label: String,
    pub input: String,
    pub callback: NameCallback,
    pub error: String,
}

pub struct Session {
    pub file: String,
    pub layer: String,
}

impl Session {
    pub fn new(file: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            layer: "tab".to_string(),
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self {
            file: String::new(),
            layer: "tab".to_string(),
        }
    }
}

pub struct TabsCommands {
    pub tab_current: String,
    pub tab_switch: String,
    pub tab_files: Vec<String>,
    pub tab_place: String,
    pub tab_saved: String,
    pub tab_joined: bool,
    pub tab_count: usize,
    pub tab_lists: Option<Vec<String>>,
    pub project_order: Vec<String>,
    pub project_hidden: Vec<String>,
    pub workspace_order: Vec<String>,
    pub workspace_hidden: Vec<String>,
    pub name_prompt: Option<NamePrompt>,
    pub tab_shown: Option<String>,
    pub tabs_skipped: Vec<String>,
    pub commands: HashMap<String, CommandHandler>,
}

impl TabsCommands {
    pub fn new() -> Self {
        let mut state = Self {
            tab_current: String::new(),
            tab_switch: String::new(),
            tab_files: Vec::new(),
            tab_place: "top".to_string(),
            tab_saved: "top".to_string(),
            tab_joined: false,
            tab_count: 1,
            tab_lists: None,
            project_order: Vec::new(),
            project_hidden: Vec::new(),
            workspace_order: Vec::new(),
            workspace_hidden: Vec::new(),
            name_prompt: None,
            tab_shown: None,
            tabs_skipped: vec![
                ".git".to_string(),
                ".hg".to_string(),
                ".svn".to_string(),
                "node_modules".to_string(),
                "target".to_string(),
            ],
            commands: HashMap::new(),
        };
        state.register_commands();
        state
    }

    pub fn tabs_go(&mut self, target: &str) -> CommandResult {
        self.tab_current = target.to_string();
        self.tab_switch = target.to_string();
        (false, String::new())
    }

    pub fn tabs_step(&mut self, delta: isize) -> CommandResult {
        let files = self.tab_files.clone();
        let i = match files
            .iter()
            .position(|f| f.as_str() == self.tab_current.as_str())
        {
            Some(i) => i,
            None => return (true, "one tab".to_string()),
        };
        if files.len() < 2 {
            return (true, "one tab".to_string());
        }
        let index = (i as isize + delta).rem_euclid(files.len() as isize) as usize;
        let target = files[index].clone();
        self.tabs_go(&target)
    }

    pub fn command_tab_prev(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tabs_step(-1)
    }

    pub fn command_tab_next(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tabs_step(1)
    }

    pub fn command_tab_open(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let file = path_to_string(&complete_path(&session.file));
        let dir = tabs_parent(&file);

        let mut names = Vec::new();
        if let Some(dir) = dir {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file()
                        && path
                            .file_name()
                            .map(|n| n.to_string_lossy().ends_with(".run"))
                            .unwrap_or(false)
                    {
                        names.push(path_to_string(&path));
                    }
                }
            }
        }
        names.sort();

        let fresh: Vec<String> = names
            .into_iter()
            .filter(|p| !self.tab_files.contains(p))
            .collect();

        if fresh.is_empty() {
            return (true, "no other page in this folder".to_string());
        }

        let first = fresh[0].clone();
        self.tab_files.push(first.clone());
        self.tabs_go(&first)
    }

    pub fn command_tab_close(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let files = self.tab_files.clone();
        if files.len() < 2 {
            return (true, "the last tab stays".to_string());
        }

        let i = files
            .iter()
            .position(|f| f.as_str() == self.tab_current)
            .unwrap_or(0);
        let cur = self.tab_current.clone();
        let mut rest = files;
        rest.retain(|f| f != &cur);
        if rest.is_empty() {
            return (true, "the last tab stays".to_string());
        }

        self.tab_files = rest.clone();
        let index = i.min(rest.len().saturating_sub(1));
        let target = rest[index].clone();
        self.tabs_go(&target)
    }

    pub fn tabs_put_place(&mut self, p: &str) {
        self.tab_place = p.to_string();
        self.tab_saved = p.to_string();
    }

    pub fn command_tab_place_next(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let now = if self.tab_place == "hidden" {
            self.tab_saved.clone()
        } else {
            self.tab_place.clone()
        };
        let next = if now == "top" { "bottom" } else { "top" };
        self.tabs_put_place(next);
        (true, format!("tabs: {}", self.tab_place))
    }

    pub fn command_tab_top(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tabs_put_place("top");
        (true, "tabs: top".to_string())
    }

    pub fn command_tab_bottom(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tabs_put_place("bottom");
        (true, "tabs: bottom".to_string())
    }

    pub fn command_tab_join(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tab_joined = !self.tab_joined;
        (
            true,
            if self.tab_joined {
                "tabs: joined".to_string()
            } else {
                "tabs: apart".to_string()
            },
        )
    }

    pub fn command_tab_hide(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        if self.tab_place == "hidden" {
            self.tab_place = self.tab_saved.clone();
        } else {
            self.tab_saved = self.tab_place.clone();
            self.tab_place = "hidden".to_string();
        }
        (true, format!("tabs: {}", self.tab_place))
    }

    pub fn command_tab_less(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tab_count = self.tab_count.saturating_sub(1).max(1);
        (true, format!("tab level: {}", self.tab_count))
    }

    pub fn command_tab_more(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tab_count = self.tab_count.saturating_add(1).min(3);
        (true, format!("tab level: {}", self.tab_count))
    }

    pub fn command_tab_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "tab")
    }

    pub fn command_tab_level_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "tab-level")
    }

    pub fn tabs_move(&mut self, delta: isize) -> CommandResult {
        let files = self.tab_files.clone();
        let moved = tabs_order_moved(&files, &self.tab_current, delta);
        if moved == files {
            (true, "the tab cannot move further".to_string())
        } else {
            self.tab_files = moved;
            let message = if delta < 0 {
                "tab moved left"
            } else {
                "tab moved right"
            };
            (true, message.to_string())
        }
    }

    pub fn command_tab_move_left(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tabs_move(-1)
    }

    pub fn command_tab_move_right(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.tabs_move(1)
    }

    pub fn hop_step<F>(
        &mut self,
        names: &[String],
        current: &str,
        dir_of: F,
        delta: isize,
        label: &str,
    ) -> CommandResult
    where
        F: Fn(&str) -> PathBuf,
    {
        let i = match names.iter().position(|n| n == current) {
            Some(i) => i,
            None => return (true, format!("one {label}")),
        };
        if names.len() < 2 {
            return (true, format!("one {label}"));
        }

        for k in 1..names.len() {
            let index =
                ((i as isize + k as isize * delta).rem_euclid(names.len() as isize)) as usize;
            let page = page_in(&dir_of(&names[index]), 2, &self.tabs_skipped);
            if let Some(page) = page {
                self.tab_show(&page);
                return self.tabs_go(&page);
            }
        }

        (true, format!("no page in any other {label}"))
    }

    pub fn project_hop(&mut self, session: &Session, delta: isize) -> CommandResult {
        let file = path_to_string(&complete_path(&session.file));
        let root = tabs_root(&file);
        let current = tabs_project(&file, &root);
        let names = tabs_arranged(
            tabs_dirs(Path::new(&root)),
            &self.project_order,
            &self.project_hidden,
            &current,
        );
        let root_path = PathBuf::from(&root);
        self.hop_step(
            &names,
            &current,
            |name| root_path.join(name),
            delta,
            "project",
        )
    }

    pub fn workspace_hop(&mut self, session: &Session, delta: isize) -> CommandResult {
        let file = path_to_string(&complete_path(&session.file));
        let root = tabs_root(&file);
        let up = match tabs_parent(&root) {
            Some(up) => up,
            None => return (true, "no workspace folder".to_string()),
        };
        let current = tabs_last(&root);
        let names = tabs_arranged(
            tabs_dirs(Path::new(&up)),
            &self.workspace_order,
            &self.workspace_hidden,
            &current,
        );
        let up_path = PathBuf::from(&up);
        self.hop_step(
            &names,
            &current,
            |name| up_path.join(name),
            delta,
            "workspace",
        )
    }

    pub fn command_project_prev(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.project_hop(session, -1)
    }

    pub fn command_project_next(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.project_hop(session, 1)
    }

    pub fn command_workspace_prev(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.workspace_hop(session, -1)
    }

    pub fn command_workspace_next(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.workspace_hop(session, 1)
    }

    pub fn command_project_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "project")
    }

    pub fn command_workspace_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "workspace")
    }

    pub fn project_names(session: &Session) -> (String, String, String) {
        let file = path_to_string(&complete_path(&session.file));
        let root = tabs_root(&file);
        let cur = tabs_project(&file, &root);
        (file, root, cur)
    }

    pub fn command_project_move_left(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, cur) = Self::project_names(session);
        let names = tabs_arranged(
            tabs_dirs(Path::new(&root)),
            &self.project_order,
            &self.project_hidden,
            &cur,
        );
        arrange_move(
            "project",
            &names,
            &mut self.project_order,
            &cur,
            -1,
        )
    }

    pub fn command_project_move_right(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, cur) = Self::project_names(session);
        let names = tabs_arranged(
            tabs_dirs(Path::new(&root)),
            &self.project_order,
            &self.project_hidden,
            &cur,
        );
        arrange_move(
            "project",
            &names,
            &mut self.project_order,
            &cur,
            1,
        )
    }

    pub fn command_workspace_move_left(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        match tabs_parent(&root) {
            Some(up) => {
                let cur = tabs_last(&root);
                let names = tabs_arranged(
                    tabs_dirs(Path::new(&up)),
                    &self.workspace_order,
                    &self.workspace_hidden,
                    &cur,
                );
                arrange_move(
                    "workspace",
                    &names,
                    &mut self.workspace_order,
                    &cur,
                    -1,
                )
            }
            None => (true, "no workspace folder".to_string()),
        }
    }

    pub fn command_workspace_move_right(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        match tabs_parent(&root) {
            Some(up) => {
                let cur = tabs_last(&root);
                let names = tabs_arranged(
                    tabs_dirs(Path::new(&up)),
                    &self.workspace_order,
                    &self.workspace_hidden,
                    &cur,
                );
                arrange_move(
                    "workspace",
                    &names,
                    &mut self.workspace_order,
                    &cur,
                    1,
                )
            }
            None => (true, "no workspace folder".to_string()),
        }
    }

    pub fn command_project_close(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, cur) = Self::project_names(session);
        let names = tabs_arranged(
            tabs_dirs(Path::new(&root)),
            &self.project_order,
            &self.project_hidden,
            &cur,
        );
        if names.len() < 2 {
            (true, "the last project stays".to_string())
        } else {
            self.project_hidden.insert(0, cur);
            self.project_hop(session, 1)
        }
    }

    pub fn command_workspace_close(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        let up = match tabs_parent(&root) {
            Some(up) => up,
            None => return (true, "no workspace folder".to_string()),
        };
        let cur = tabs_last(&root);
        let names = tabs_arranged(
            tabs_dirs(Path::new(&up)),
            &self.workspace_order,
            &self.workspace_hidden,
            &cur,
        );
        if names.len() < 2 {
            (true, "the last workspace stays".to_string())
        } else {
            self.workspace_hidden.insert(0, cur);
            self.workspace_hop(session, 1)
        }
    }

    pub fn command_project_open(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.project_hidden.clear();
        (true, "all projects shown".to_string())
    }

    pub fn command_workspace_open(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        self.workspace_hidden.clear();
        (true, "all workspaces shown".to_string())
    }

    pub fn ask_name<F>(&mut self, label: &str, callback: F) -> CommandResult
    where
        F: FnMut(&mut TabsCommands, &mut Session, &str) -> CommandResult + 'static,
    {
        self.name_prompt = Some(NamePrompt {
            label: label.to_string(),
            input: String::new(),
            callback: Box::new(callback),
            error: String::new(),
        });
        (true, "type the name".to_string())
    }

    pub fn submit_name(&mut self, session: &mut Session, input: &str) -> CommandResult {
        let mut prompt = match self.name_prompt.take() {
            Some(prompt) => prompt,
            None => return (true, "no name prompt".to_string()),
        };
        prompt.input = input.to_string();
        (prompt.callback)(self, session, input)
    }

    pub fn make_new(&mut self, parent: &str, name: &str, label: &str) -> CommandResult {
        let dir = Path::new(parent).join(name);
        if dir.exists() {
            return (true, format!("that {label} already exists"));
        }

        let page = dir.join("page.run");
        let result = (|| -> std::io::Result<()> {
            fs::create_dir(&dir)?;
            let content = format!(
                "title start\nkind: default\ntags: page\n{}\ntitle end\n",
                name.to_uppercase()
            );
            fs::write(&page, content)?;
            Ok(())
        })();

        match result {
            Ok(()) => {
                self.tab_lists = None;
                let page = path_to_string(&page);
                self.tab_show(&page);
                self.tabs_go(&page)
            }
            Err(_) => (true, format!("could not create {label}")),
        }
    }

    pub fn remove_dir(
        &mut self,
        session: &mut Session,
        dir: &Path,
        hop: fn(&mut TabsCommands, &mut Session) -> CommandResult,
        label: &str,
    ) -> CommandResult {
        let target_base = dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| env::current_dir().unwrap_or_default());
        let last = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = target_base.join(format!(".removed-{last}"));

        if target.exists() {
            return (
                true,
                format!("{label} already removed once: {}", path_to_string(&target)),
            );
        }

        let r = hop(self, session);
        if r.0 {
            return r;
        }

        match fs::rename(dir, &target) {
            Ok(()) => {
                let prefix = format!("{}/", path_to_string(dir));
                self.tab_files.retain(|f| !f.starts_with(&prefix));
                self.tab_lists = None;
                r
            }
            Err(_) => (true, format!("could not remove {label}")),
        }
    }

    fn hop_project(tabs: &mut TabsCommands, session: &mut Session) -> CommandResult {
        tabs.project_hop(session, 1)
    }

    fn hop_workspace(tabs: &mut TabsCommands, session: &mut Session) -> CommandResult {
        tabs.workspace_hop(session, 1)
    }

    pub fn command_project_new(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        self.ask_name("project", move |tabs, _session, nm| {
            tabs.make_new(&root, nm, "project")
        })
    }

    pub fn command_workspace_new(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        match tabs_parent(&root) {
            Some(up) => self.ask_name("workspace", move |tabs, _session, nm| {
                tabs.make_new(&up, nm, "workspace")
            }),
            None => (true, "no workspace folder".to_string()),
        }
    }

    pub fn command_project_remove(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, cur) = Self::project_names(session);
        let dir = Path::new(&root).join(cur);
        self.remove_dir(session, &dir, Self::hop_project, "project")
    }

    pub fn command_workspace_remove(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        let dir = PathBuf::from(&root);
        self.remove_dir(session, &dir, Self::hop_workspace, "workspace")
    }

    pub fn command_project_new_auto(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        self.ask_name("project", move |tabs, _session, nm| {
            let chosen = pick_name(nm, Path::new(&root));
            tabs.make_new(&root, &chosen, "project")
        })
    }

    pub fn command_workspace_new_auto(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        match tabs_parent(&root) {
            Some(up) => self.ask_name("workspace", move |tabs, _session, nm| {
                let chosen = pick_name(nm, Path::new(&up));
                tabs.make_new(&up, &chosen, "workspace")
            }),
            None => (true, "no workspace folder".to_string()),
        }
    }

    pub fn command_project_rename(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, cur) = Self::project_names(session);
        let old = Path::new(&root).join(cur);
        let parent = PathBuf::from(&root);
        self.ask_name("rename project", move |tabs, _session, nm| {
            let new = parent.join(nm);
            tabs.rename_dir(&old, &new, "project")
        })
    }

    pub fn command_workspace_rename(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let (_, root, _) = Self::project_names(session);
        match tabs_parent(&root) {
            Some(up) => {
                let old = PathBuf::from(&root);
                let parent = PathBuf::from(&up);
                self.ask_name("rename workspace", move |tabs, _session, nm| {
                    let new = parent.join(nm);
                    tabs.rename_dir(&old, &new, "workspace")
                })
            }
            None => (true, "no workspace folder".to_string()),
        }
    }

    pub fn rename_dir(&mut self, dir: &Path, new: &Path, label: &str) -> CommandResult {
        if new.exists() {
            return (true, format!("that {label} already exists"));
        }

        let old = format!("{}/", path_to_string(dir));
        let fresh = format!("{}/", path_to_string(new));
        let moved = |f: &String| -> String {
            if f.starts_with(&old) {
                format!("{}{}", fresh, &f[old.len()..])
            } else {
                f.clone()
            }
        };

        let cur = self.tab_current.clone();
        match fs::rename(dir, new) {
            Ok(()) => {
                let target = moved(&cur);
                self.tab_files = self.tab_files.iter().map(|f| moved(f)).collect();
                self.tab_lists = None;
                self.tabs_go(&target)
            }
            Err(_) => (true, format!("could not rename {label}")),
        }
    }

    pub fn rename_tab(&mut self, base: &Path, cur: &str, nm: &str) -> CommandResult {
        let new = path_to_string(&base.join(nm));
        if nm == ".run" || Path::new(&new).exists() {
            return (true, "that tab already exists".to_string());
        }

        match fs::rename(cur, &new) {
            Ok(()) => {
                self.tab_files = self
                    .tab_files
                    .iter()
                    .map(|f| {
                        if f.as_str() == cur {
                            new.clone()
                        } else {
                            f.clone()
                        }
                    })
                    .collect();
                self.tab_lists = None;
                self.tabs_go(&new)
            }
            Err(_) => (true, "could not rename tab".to_string()),
        }
    }

    pub fn command_tab_rename(
        &mut self,
        _session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        let cur = self.tab_current.clone();
        let base = Path::new(&cur)
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        self.ask_name("rename tab", move |tabs, _session, nm| {
            let final_name = if nm.ends_with(".run") {
                nm.to_string()
            } else {
                format!("{nm}.run")
            };
            tabs.rename_tab(&base, &cur, &final_name)
        })
    }

    pub fn tab_show(&mut self, page: &str) {
        self.tab_shown = Some(page.to_string());
    }

    fn command_tab_move_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "tab-move")
    }

    fn command_project_move_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "project-move")
    }

    fn command_workspace_move_mode(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "workspace-move")
    }

    fn command_tab_move_back(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "tab")
    }

    fn command_project_move_back(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "project")
    }

    fn command_workspace_move_back(
        &mut self,
        session: &mut Session,
        _words: &[String],
    ) -> CommandResult {
        set_layer_command(session, "workspace")
    }

    pub fn register_commands(&mut self) {
        self.commands
            .insert("tab-move-left".to_string(), Self::command_tab_move_left);
        self.commands
            .insert("tab-move-right".to_string(), Self::command_tab_move_right);
        self.commands
            .insert("tab-mode".to_string(), Self::command_tab_mode);
        self.commands.insert(
            "tab-level-mode".to_string(),
            Self::command_tab_level_mode,
        );
        self.commands
            .insert("tab-prev".to_string(), Self::command_tab_prev);
        self.commands
            .insert("tab-next".to_string(), Self::command_tab_next);
        self.commands
            .insert("tab-open".to_string(), Self::command_tab_open);
        self.commands
            .insert("tab-close".to_string(), Self::command_tab_close);
        self.commands.insert(
            "tab-place-next".to_string(),
            Self::command_tab_place_next,
        );
        self.commands
            .insert("tab-top".to_string(), Self::command_tab_top);
        self.commands
            .insert("tab-bottom".to_string(), Self::command_tab_bottom);
        self.commands
            .insert("tab-join".to_string(), Self::command_tab_join);
        self.commands
            .insert("tab-hide".to_string(), Self::command_tab_hide);
        self.commands
            .insert("tab-less".to_string(), Self::command_tab_less);
        self.commands
            .insert("tab-more".to_string(), Self::command_tab_more);

        self.commands.insert(
            "project-prev".to_string(),
            Self::command_project_prev,
        );
        self.commands.insert(
            "project-next".to_string(),
            Self::command_project_next,
        );
        self.commands.insert(
            "workspace-prev".to_string(),
            Self::command_workspace_prev,
        );
        self.commands.insert(
            "workspace-next".to_string(),
            Self::command_workspace_next,
        );
        self.commands.insert(
            "project-mode".to_string(),
            Self::command_project_mode,
        );
        self.commands.insert(
            "workspace-mode".to_string(),
            Self::command_workspace_mode,
        );

        self.commands.insert(
            "project-move-left".to_string(),
            Self::command_project_move_left,
        );
        self.commands.insert(
            "project-move-right".to_string(),
            Self::command_project_move_right,
        );
        self.commands.insert(
            "workspace-move-left".to_string(),
            Self::command_workspace_move_left,
        );
        self.commands.insert(
            "workspace-move-right".to_string(),
            Self::command_workspace_move_right,
        );
        self.commands.insert(
            "project-close".to_string(),
            Self::command_project_close,
        );
        self.commands.insert(
            "workspace-close".to_string(),
            Self::command_workspace_close,
        );
        self.commands.insert(
            "project-open".to_string(),
            Self::command_project_open,
        );
        self.commands.insert(
            "workspace-open".to_string(),
            Self::command_workspace_open,
        );

        self.commands
            .insert("project-new".to_string(), Self::command_project_new);
        self.commands.insert(
            "workspace-new".to_string(),
            Self::command_workspace_new,
        );
        self.commands.insert(
            "project-remove".to_string(),
            Self::command_project_remove,
        );
        self.commands.insert(
            "workspace-remove".to_string(),
            Self::command_workspace_remove,
        );

        self.commands.insert(
            "project-new".to_string(),
            Self::command_project_new_auto,
        );
        self.commands.insert(
            "workspace-new".to_string(),
            Self::command_workspace_new_auto,
        );
        self.commands.insert(
            "project-rename".to_string(),
            Self::command_project_rename,
        );
        self.commands.insert(
            "workspace-rename".to_string(),
            Self::command_workspace_rename,
        );
        self.commands
            .insert("tab-rename".to_string(), Self::command_tab_rename);

        self.commands.insert(
            "tab-move-mode".to_string(),
            Self::command_tab_move_mode,
        );
        self.commands.insert(
            "project-move-mode".to_string(),
            Self::command_project_move_mode,
        );
        self.commands.insert(
            "workspace-move-mode".to_string(),
            Self::command_workspace_move_mode,
        );
        self.commands
            .insert("tab-move-back".to_string(), Self::command_tab_move_back);
        self.commands.insert(
            "project-move-back".to_string(),
            Self::command_project_move_back,
        );
        self.commands.insert(
            "workspace-move-back".to_string(),
            Self::command_workspace_move_back,
        );
    }
}

impl Default for TabsCommands {
    fn default() -> Self {
        Self::new()
    }
}

fn set_layer_command(session: &mut Session, layer: &str) -> CommandResult {
    session.layer = layer.to_string();
    (true, format!("layer: {layer}"))
}

fn arrange_move(
    kind: &str,
    names: &[String],
    order: &mut Vec<String>,
    current: &str,
    delta: isize,
) -> CommandResult {
    let moved = tabs_order_moved(names, current, delta);
    if moved.as_slice() == names {
        (true, format!("the {kind} cannot move further"))
    } else {
        *order = moved;
        let direction = if delta < 0 { "left" } else { "right" };
        (true, format!("{kind} moved {direction}"))
    }
}

fn page_in(dir: &Path, depth: usize, skipped: &[String]) -> Option<String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return None,
    };

    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort_by(|a, b| path_to_string(a).cmp(&path_to_string(b)));

    for path in &paths {
        let name = path_to_string(path);
        if name.ends_with(".run") && path.is_file() {
            return Some(name);
        }
    }

    if depth > 0 {
        for path in &paths {
            let name = match path.file_name() {
                Some(name) => name.to_string_lossy().into_owned(),
                None => continue,
            };
            if path.is_dir()
                && !name.starts_with('.')
                && !skipped.iter().any(|skipped_name| skipped_name == &name)
            {
                if let Some(page) = page_in(path, depth - 1, skipped) {
                    return Some(page);
                }
            }
        }
    }

    None
}

fn next_number(dir: &Path) -> String {
    let mut n = tabs_dirs(dir).len() + 1;
    while dir.join(n.to_string()).is_dir() {
        n += 1;
    }
    n.to_string()
}

fn pick_name(nm: &str, dir: &Path) -> String {
    if nm.is_empty() {
        next_number(dir)
    } else {
        nm.to_string()
    }
}

fn tabs_dirs(dir: &Path) -> Vec<String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn tabs_arranged(
    names: Vec<String>,
    order: &[String],
    hidden: &[String],
    current: &str,
) -> Vec<String> {
    let mut arranged: Vec<String> = names
        .into_iter()
        .filter(|name| {
            name.as_str() == current || !hidden.iter().any(|hidden_name| hidden_name == name)
        })
        .collect();
    arranged.sort_by_key(|name| {
        order
            .iter()
            .position(|ordered| ordered == name)
            .unwrap_or(usize::MAX)
    });
    arranged
}

fn tabs_order_moved(names: &[String], current: &str, delta: isize) -> Vec<String> {
    let mut moved = names.to_vec();
    if let Some(i) = names.iter().position(|name| name.as_str() == current) {
        let target = i as isize + delta;
        if target >= 0 && (target as usize) < moved.len() {
            let item = moved.remove(i);
            moved.insert(target as usize, item);
        }
    }
    moved
}

fn tabs_parent(path: &str) -> Option<String> {
    Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(path_to_string)
}

fn tabs_last(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

fn tabs_root(file: &str) -> String {
    let path = Path::new(file);
    let start = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut dir = start.clone();

    loop {
        if contains_run_page(&dir) {
            return dir
                .parent()
                .map(path_to_string)
                .unwrap_or_else(|| path_to_string(&dir));
        }
        match dir.parent() {
            Some(parent) if !parent.as_os_str().is_empty() && parent != dir.as_path() => {
                dir = parent.to_path_buf();
            }
            _ => break,
        }
    }

    start
        .parent()
        .map(path_to_string)
        .unwrap_or_else(|| path_to_string(&start))
}

fn contains_run_page(dir: &Path) -> bool {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return false,
    };
    entries.flatten().any(|entry| {
        entry.path().is_file() && entry.file_name().to_string_lossy().ends_with(".run")
    })
}

fn tabs_project(file: &str, root: &str) -> String {
    if let Ok(relative) = Path::new(file).strip_prefix(root) {
        let mut components = relative.components();
        if let Some(first) = components.next() {
            let name = first.as_os_str().to_string_lossy().into_owned();
            if components.next().is_some() {
                return name;
            }
        }
    }
    tabs_last(root)
}

fn complete_path(path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
