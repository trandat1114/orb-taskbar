//! The expanded panel: builds rows from the cached sources and executes selections.

use std::time::{Duration, Instant};

use orb_core::geometry::{Point, Rect};
use orb_core::input::Key;
use orb_core::layout::{Direction, place_panel};
use orb_core::search::{Action, Item, ItemKind, search};
use orb_core::state::{OrbState, Trigger};
use orb_core::system::{InstalledApp, Monitor};
use orb_launcher::{
    app_item, installed_items, quick_settings_count, shell_source, system_commands, windows_settings,
};
use orb_platform_windows::{self as platform, Hook, HookKind, MenuEntry, VolumeWatch, Window, WindowKind};
use orb_renderer::open_transition;
use orb_settings::{ActiveClick, Animation, FIELDS, PinnedApp};
use orb_ui::{Command, HEIGHT, Mode, Panel, Row, StatusTarget, WIDTH};
use orb_window_manager::{ActiveBehavior, AppGroup, Command as WindowCommand, Identifier, decide};

use crate::controller::{Controller, timer};
use crate::graphics::theme;
use crate::worker::Job;

const INDEX_STALE: Duration = Duration::from_secs(15 * 60);
const FILES_STALE: Duration = Duration::from_secs(10 * 60);

/// Panel model, its window and every cached search source.
pub struct PanelHost {
    pub window: Option<Window>,
    pub model: Panel,
    pub scale: f32,
    size: (u32, u32),
    pub identifier: Identifier,
    installed: Vec<Item>,
    files: Vec<Item>,
    settings_pages: Vec<Item>,
    system: Vec<Item>,
    groups: Vec<AppGroup>,
    open_hooks: Option<Hook>,
    volume: Option<VolumeWatch>,
    indexed: Option<Instant>,
    indexing: bool,
    scanned: Option<Instant>,
    scanning: bool,
}

impl PanelHost {
    pub fn new(cached_apps: Vec<InstalledApp>) -> Self {
        let mut this = Self {
            window: None,
            model: Panel::default(),
            scale: 1.0,
            size: (0, 0),
            identifier: Identifier::default(),
            installed: Vec::new(),
            files: Vec::new(),
            settings_pages: windows_settings(),
            system: system_commands(),
            groups: Vec::new(),
            open_hooks: None,
            volume: None,
            indexed: None,
            indexing: false,
            scanned: None,
            scanning: false,
        };
        this.set_installed(cached_apps);
        this.indexed = None; // the cache is shown at once, but still refreshed
        this
    }

    pub fn set_installed(&mut self, apps: Vec<InstalledApp>) {
        self.identifier = Identifier::new(&apps);
        self.installed = installed_items(&apps);
        self.indexed = Some(Instant::now());
        self.indexing = false;
    }

    pub fn index_failed(&mut self) {
        self.indexing = false;
    }

    pub fn set_files(&mut self, files: Vec<Item>) {
        self.files = files;
        self.scanned = Some(Instant::now());
        self.scanning = false;
    }

    fn group(&self, key: &str) -> Option<&AppGroup> {
        self.groups.iter().find(|g| g.key.eq_ignore_ascii_case(key))
    }
}

fn stale(stamp: Option<Instant>, age: Duration) -> bool {
    stamp.is_none_or(|s| s.elapsed() > age)
}

impl Controller {
    pub(crate) fn request_app_index(&mut self) {
        if !self.panel.indexing && stale(self.panel.indexed, INDEX_STALE) {
            self.panel.indexing = true;
            self.worker.send(Job::IndexApps);
        }
    }

    fn request_file_scan(&mut self) {
        if !self.settings.file_search {
            self.panel.files.clear();
            self.panel.scanned = None;
        } else if !self.panel.scanning && stale(self.panel.scanned, FILES_STALE) && !self.safe_mode {
            self.panel.scanning = true;
            self.worker.send(Job::ScanFiles(platform::user_folders()));
        }
    }

    pub(crate) fn open_panel(&mut self) {
        self.reload_settings_if_changed();
        if self.panel.window.is_none() {
            match Window::create(WindowKind::Panel, "Orb Panel") {
                Ok(window) => self.panel.window = Some(window),
                Err(error) => {
                    tracing::error!(%error, "cannot create the panel");
                    return;
                }
            }
        }
        self.panel.model.reset();
        self.panel.model.status = platform::read_status(self.last_app_window);
        self.panel.groups = self.panel.identifier.group(platform::enumerate_windows());
        self.rebuild_rows(false);

        let orb = self.orb.rect();
        let monitors = platform::monitors();
        let Some(monitor) = Monitor::nearest(&monitors, orb.center()) else { return };
        // Shrinks as a whole on work areas too small for the design size.
        let work = monitor.work;
        let scale = monitor.scale.min(work.w as f32 / WIDTH).min(work.h as f32 / HEIGHT);
        let size = ((WIDTH * scale).round() as i32, (HEIGHT * scale).round() as i32);
        let (rect, direction) = place_panel(orb, size, work, (8.0 * scale).round() as i32);
        self.panel.scale = scale;
        self.panel.size = (rect.w as u32, rect.h as u32);
        if let Some(window) = &self.panel.window {
            window.set_rect(rect);
        }
        self.render_panel();
        self.animate_panel(rect, direction);
        if let Some(window) = &self.panel.window {
            window.show_focused();
        }

        // Window, volume and clock updates are only of interest while visible.
        self.panel.open_hooks = Some(Hook::new(HookKind::WindowList));
        self.panel.volume = VolumeWatch::new();
        self.schedule_clock();
        self.request_app_index();
        self.request_file_scan();
    }

    fn animate_panel(&mut self, rect: Rect, direction: Direction) {
        let transition =
            open_transition(self.settings.animation != Animation::Static, self.reduced_motion());
        let (w, h) = (rect.w as f32, rect.h as f32);
        let origin = match direction {
            Direction::Right => (0.0, h * 0.1),
            Direction::Left => (w, h * 0.1),
            Direction::Below => (w * 0.1, 0.0),
            Direction::Above => (w * 0.1, h),
        };
        if let Some(surface) = &self.graphics.panel
            && let Err(error) = self.graphics.compositor.open(surface, transition, origin)
        {
            tracing::warn!(%error, "transition failed");
        }
    }

    pub(crate) fn close_panel(&mut self) {
        self.panel.open_hooks = None;
        self.panel.volume = None;
        platform::stop_timer(timer::LIST_REFRESH);
        platform::stop_timer(timer::CLOCK);
        if let Some(window) = &self.panel.window {
            window.hide();
        }
        self.panel.model.set_rows(Vec::new(), false);
        self.panel.groups.clear();
        self.save("recent.json", &self.recent);
    }

    pub(crate) fn render_panel(&mut self) {
        if !self.state().is_open() {
            return;
        }
        let Some(window) = &self.panel.window else { return };
        let scene = self.panel.model.scene(&theme(&self.settings));
        for source in self.graphics.draw_panel(window, self.panel.size, self.panel.scale, &scene) {
            self.worker.send(Job::Icon(source));
        }
    }

    pub(crate) fn focus_search(&mut self) {
        if let Some(window) = &self.panel.window {
            window.show_focused();
        }
        self.panel.model.mode = Mode::Browse;
        self.panel.model.select_all();
        self.rebuild_rows(false);
        self.render_panel();
    }

    pub(crate) fn refresh_status(&mut self) {
        if !self.state().is_open() {
            return;
        }
        let status = platform::read_status(self.last_app_window);
        if status != self.panel.model.status {
            self.panel.model.status = status;
            self.render_panel();
        }
    }

    pub(crate) fn refresh_windows(&mut self) {
        if !self.state().is_open() {
            return;
        }
        self.panel.groups = self.panel.identifier.group(platform::enumerate_windows());
        self.rebuild_rows(true);
        self.render_panel();
    }

    // ---- rows ----

    fn app_row(&self, key: &str, name: &str, target: &str, kind: ItemKind) -> Item {
        let mut item = app_item(key, name, target, kind);
        let Some(group) = self.panel.group(key) else { return item };
        item.running = true;
        item.windows = group.windows.len();
        item.active = group.windows.iter().any(|w| Some(w.id) == self.last_app_window);
        if item.icon.is_none() {
            item.icon = group.windows[0].exe.clone();
        }
        let first = &group.windows[0].title;
        let subtitle = match item.windows {
            1 => first.clone(),
            n => format!("{n} windows · → to choose"),
        };
        item.keywords(first).subtitle(subtitle)
    }

    fn window_rows(&self, group: &AppGroup) -> Vec<Item> {
        group
            .windows
            .iter()
            .map(|w| {
                let state = if w.minimized { " · minimized" } else { "" };
                let mut item = Item::new(
                    format!("win:{}", w.id.0),
                    w.title.clone(),
                    ItemKind::Window,
                    Action::Window(w.id),
                )
                .subtitle(format!("{}{state}", group.name))
                .keywords(&group.name);
                item.icon = w.exe.clone();
                item.running = true;
                item.active = Some(w.id) == self.last_app_window;
                item
            })
            .collect()
    }

    fn pinned_rows(&self) -> Vec<Item> {
        self.settings.pinned.iter().map(|p| self.app_row(&p.id, &p.name, &p.id, ItemKind::Pinned)).collect()
    }

    fn running_rows(&self) -> Vec<Item> {
        self.panel
            .groups
            .iter()
            .map(|g| self.app_row(&g.key, &g.name, &g.launch_target, ItemKind::Running))
            .collect()
    }

    fn custom_rows(&self) -> Vec<Item> {
        self.settings
            .commands
            .iter()
            .map(|c| {
                let action = Action::Open { target: c.path.clone(), args: c.arguments.clone() };
                Item::new(format!("cmd:{}", c.name), c.name.clone(), ItemKind::Custom, action)
                    .subtitle(c.path.clone())
                    .glyph('\u{E756}')
            })
            .collect()
    }

    fn is_pinned(&self, key: &str) -> bool {
        self.settings.pinned.iter().any(|p| p.id.eq_ignore_ascii_case(key))
    }

    fn home_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |section, items: Vec<Item>| {
            rows.extend(items.into_iter().map(|item| Row { section, item }));
        };

        let mut attention = Vec::new();
        let notice = |key: &str, title: &str, text: &str| {
            Item::new(key, title, ItemKind::System, Action::OpenSettings).subtitle(text).glyph('\u{E7BA}')
        };
        if self.safe_mode {
            attention.push(notice("warn:safe", "Safe mode", "Running with defaults after repeated crashes."));
        }
        if let Some(problem) = &self.hotkey_problem {
            attention.push(notice("warn:hotkey", "Search shortcut unavailable", problem));
        }
        add("Attention", attention);
        add("Pinned", self.pinned_rows());
        add(
            "Running",
            self.running_rows().into_iter().filter(|i| !self.is_pinned(&i.key["app:".len()..])).collect(),
        );
        let mut quick: Vec<Item> =
            self.panel.settings_pages.iter().take(quick_settings_count()).cloned().collect();
        quick.extend(self.panel.system.iter().find(|i| i.key == "orb:settings").cloned());
        add("Quick Settings", quick);
        add(
            "Recent",
            self.recent
                .0
                .iter()
                .filter(|r| self.panel.group(&r.key).is_none() && !self.is_pinned(&r.key))
                .take(5)
                .map(|r| app_item(&r.key, &r.name, &r.target, ItemKind::Recent))
                .collect(),
        );
        add("Commands", self.custom_rows());
        add("System", self.panel.system.iter().filter(|i| i.key.starts_with("sys:")).cloned().collect());
        rows
    }

    fn settings_rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = FIELDS
            .iter()
            .enumerate()
            .map(|(i, name)| Row {
                section: "Settings",
                item: Item::new(format!("set:{i}"), *name, ItemKind::System, Action::Setting(i))
                    .subtitle(orb_settings::value(&self.settings, i))
                    .glyph('\u{E713}'),
            })
            .collect();
        let edit = Item::new("set:file", "Edit settings.json", ItemKind::System, Action::EditSettingsFile)
            .subtitle("Colours, game lists, custom commands")
            .glyph('\u{E70F}');
        let mut restore =
            Item::new("set:restore", "Restore defaults", ItemKind::System, Action::RestoreDefaults)
                .subtitle("Settings and positions; a .bak copy is kept")
                .glyph('\u{E7A7}');
        restore.confirm = true;
        rows.extend([edit, restore].map(|item| Row { section: "Advanced", item }));
        rows
    }

    /// Uses only cached sources and the window snapshot: no disk or window scan here.
    pub(crate) fn rebuild_rows(&mut self, keep: bool) {
        let mode = self.panel.model.mode.clone();
        let query = self.panel.model.query().trim().to_string();
        let rows = match &mode {
            Mode::Settings => self.settings_rows(),
            Mode::Windows(key) if self.panel.group(key).is_some() => self
                .panel
                .group(key)
                .map(|g| self.window_rows(g))
                .unwrap_or_default()
                .into_iter()
                .map(|item| Row { section: "Windows", item })
                .collect(),
            _ if query.is_empty() => self.home_rows(),
            _ => {
                let windows: Vec<Item> = self
                    .panel
                    .groups
                    .iter()
                    .filter(|g| g.windows.len() > 1)
                    .flat_map(|g| self.window_rows(g))
                    .collect();
                let (running, pinned, custom) =
                    (self.running_rows(), self.pinned_rows(), self.custom_rows());
                let sources = running
                    .iter()
                    .chain(&windows)
                    .chain(&pinned)
                    .chain(&custom)
                    .chain(&self.panel.installed)
                    .chain(&self.panel.settings_pages)
                    .chain(&self.panel.system)
                    .chain(&self.panel.files);
                search(&query, sources, 40)
                    .into_iter()
                    .map(|item| {
                        // An installed hit shows the running state of its app.
                        let item = match (&item.kind, &item.action) {
                            (ItemKind::Installed, Action::App { key, name, target }) => {
                                self.app_row(key, name, target, ItemKind::Installed)
                            }
                            _ => item.clone(),
                        };
                        Row { section: "Results", item }
                    })
                    .collect()
            }
        };
        self.panel.model.set_rows(rows, keep);
    }

    // ---- input ----

    pub fn panel_key(&mut self, key: Key) {
        if let Some(command) = self.panel.model.key(key) {
            self.panel_command(command);
        }
    }

    pub fn panel_char(&mut self, c: char) {
        if let Some(command) = self.panel.model.character(c) {
            self.panel_command(command);
        }
    }

    pub(crate) fn panel_wheel(&mut self, notches: f32) {
        self.panel.model.wheel(notches);
        self.render_panel();
    }

    fn to_panel(&self, local: Point) -> (f32, f32) {
        (local.x as f32 / self.panel.scale, local.y as f32 / self.panel.scale)
    }

    pub(crate) fn panel_click(&mut self, local: Point) {
        let (x, y) = self.to_panel(local);
        if let Some(target) = self.panel.model.status_at(x, y) {
            self.status_click(target);
        } else if let Some(index) = self.panel.model.row_at(x, y) {
            let command = self.panel.model.invoke(index);
            self.panel_command(command);
        }
    }

    pub(crate) fn panel_context(&mut self, local: Point) {
        let (x, y) = self.to_panel(local);
        if let Some(index) = self.panel.model.row_at(x, y) {
            self.item_menu(index, platform::cursor());
        }
    }

    fn status_click(&mut self, target: StatusTarget) {
        let page = match target {
            StatusTarget::Volume => {
                platform::toggle_mute();
                self.refresh_status();
                return;
            }
            StatusTarget::Clock => "ms-settings:dateandtime",
            StatusTarget::Network => "ms-settings:network-status",
            StatusTarget::Battery => "ms-settings:powersleep",
            StatusTarget::Language => "ms-settings:regionlanguage",
        };
        platform::open(page, "");
        self.fire(Trigger::Dismiss);
    }

    fn panel_command(&mut self, command: Command) {
        match command {
            Command::QueryChanged => {
                self.panel.model.mode = Mode::Browse;
                let empty = self.panel.model.query().trim().is_empty();
                self.fire(if empty { Trigger::QueryCleared } else { Trigger::QueryEntered });
                self.rebuild_rows(false);
            }
            Command::Invoke(index) => {
                if let Some(row) = self.panel.model.rows().get(index) {
                    let action = row.item.action.clone();
                    self.execute(action);
                }
            }
            Command::Adjust(index, step) => {
                if let Some(Action::Setting(field)) = self.panel.model.rows().get(index).map(|r| &r.item.action) {
                    orb_settings::adjust(&mut self.settings, *field, step);
                    self.store_settings();
                    self.rebuild_rows(true);
                }
            }
            Command::Menu(index) => {
                let (x, y) = self.panel.model.anchor(index);
                if let Some(window) = &self.panel.window {
                    let rect = window.rect();
                    let at = Point::new(
                        rect.x + (x * self.panel.scale) as i32,
                        rect.y + (y * self.panel.scale) as i32,
                    );
                    self.item_menu(index, at);
                }
            }
            Command::Drill(key) => {
                self.panel.model.mode = Mode::Windows(key);
                self.panel.model.clear_query();
                self.rebuild_rows(false);
            }
            Command::Back => {
                self.panel.model.mode = Mode::Browse;
                self.panel.model.clear_query();
                self.rebuild_rows(false);
            }
            Command::Dismiss => self.dismiss(),
            Command::Paste => {
                if let Some(text) = platform::clipboard_text()
                    && let Some(changed) = self.panel.model.insert(text.lines().next().unwrap_or_default())
                {
                    self.panel_command(changed);
                }
            }
            Command::Redraw => {}
        }
        self.render_panel();
    }

    // ---- actions ----

    fn execute(&mut self, action: Action) {
        match action {
            Action::App { key, target, .. } => self.activate_app(&key, &target),
            Action::Window(window) => platform::activate(window),
            Action::Open { target, args } => {
                if !platform::open(&target, &args) {
                    tracing::warn!(target, "could not open");
                }
            }
            Action::System(command) => platform::run_system(command),
            Action::Setting(field) => {
                orb_settings::adjust(&mut self.settings, field, 1);
                self.store_settings();
                self.rebuild_rows(true);
                return;
            }
            Action::OpenSettings => {
                self.open_settings();
                return;
            }
            Action::EditSettingsFile => {
                if !self.data.join("settings.json").exists() {
                    self.save("settings.json", &self.settings);
                }
                let path = self.data.join("settings.json");
                platform::open("notepad.exe", &format!("\"{}\"", path.display()));
            }
            Action::RestoreDefaults => {
                if let Err(error) = orb_recovery::restore_defaults(&self.data) {
                    tracing::warn!(%error, "restore failed");
                    return;
                }
                self.settings = Default::default();
                self.store_settings();
                self.reset_position();
                self.rebuild_rows(true);
                return;
            }
            Action::ToggleOrb => self.toggle_orb(),
            Action::Exit => self.quit = true,
        }
        // Actions run first, while we still own the foreground and may hand it over.
        self.fire(Trigger::Dismiss);
    }

    pub(crate) fn open_settings(&mut self) {
        if self.state() == OrbState::GamingHidden {
            return;
        }
        if !self.state().is_open() {
            self.fire(Trigger::Click);
        }
        if let Some(window) = &self.panel.window {
            window.show_focused();
        }
        self.panel.model.mode = Mode::Settings;
        self.panel.model.clear_query();
        self.rebuild_rows(false);
        self.render_panel();
    }

    fn activate_app(&mut self, key: &str, target: &str) {
        let windows = self.panel.group(key).map(|g| g.windows.as_slice()).unwrap_or_default();
        // Only "active" if it really was in front; the desktop or taskbar may have taken over.
        let desktop = platform::foreground().is_some_and(platform::is_desktop_or_taskbar);
        let active = self.last_app_window.filter(|_| !desktop);
        let behavior = match self.settings.active_click {
            ActiveClick::Minimize => ActiveBehavior::Minimize,
            ActiveClick::DoNothing => ActiveBehavior::DoNothing,
            ActiveClick::CycleWindows => ActiveBehavior::Cycle,
        };
        match decide(windows, active, behavior) {
            WindowCommand::Launch => {
                platform::open(&shell_source(target), "");
            }
            WindowCommand::Activate(window) => platform::activate(window),
            WindowCommand::Minimize(window) => platform::minimize(window),
        }
    }

    pub(crate) fn activate_pinned(&mut self, index: usize) {
        let Some(pin) = self.settings.pinned.get(index).cloned() else { return };
        self.panel.groups = self.panel.identifier.group(platform::enumerate_windows());
        self.activate_app(&pin.id, &pin.id);
        self.fire(Trigger::Dismiss);
    }

    fn item_menu(&mut self, index: usize, at: Point) {
        let Some(item) = self.panel.model.rows().get(index).map(|r| r.item.clone()) else { return };
        let entry = |id, label: &str| MenuEntry { id, label: label.into(), checked: false };
        let mut entries = Vec::new();
        match &item.action {
            Action::Window(_) => entries.extend([entry(1, "Switch to"), entry(3, "Minimize")]),
            Action::App { key, .. } => {
                let running = self.panel.group(key).is_some();
                entries.push(entry(2, if running { "Open new instance" } else { "Open" }));
                if running {
                    entries.extend([entry(1, "Restore / activate"), entry(3, "Minimize all windows")]);
                }
                match self.settings.pinned.iter().position(|p| p.id.eq_ignore_ascii_case(key)) {
                    None => entries.push(entry(4, "Pin")),
                    Some(position) => {
                        entries.push(entry(5, "Unpin"));
                        if position > 0 {
                            entries.push(entry(6, "Move up"));
                        }
                        if position + 1 < self.settings.pinned.len() {
                            entries.push(entry(7, "Move down"));
                        }
                    }
                }
            }
            _ => return,
        }
        let Some(window) = &self.panel.window else { return };
        let Some(chosen) = platform::show_menu(window, &entries, at) else { return };

        match (&item.action, chosen) {
            (Action::Window(window), 1) => {
                platform::activate(*window);
                self.fire(Trigger::Dismiss);
            }
            (Action::Window(window), 3) => platform::minimize(*window),
            (Action::App { key, name, target }, choice) => self.app_menu(choice, key, name, target),
            _ => {}
        }
    }

    fn app_menu(&mut self, choice: u32, key: &str, name: &str, target: &str) {
        let windows: Vec<_> =
            self.panel.group(key).map(|g| g.windows.iter().map(|w| w.id).collect()).unwrap_or_default();
        let position = self.settings.pinned.iter().position(|p| p.id.eq_ignore_ascii_case(key));
        match (choice, position) {
            (1, _) => {
                if let Some(&first) = windows.first() {
                    platform::activate(first);
                }
                self.fire(Trigger::Dismiss);
                return;
            }
            (2, _) => {
                platform::open(&shell_source(target), "");
                self.fire(Trigger::Dismiss);
                return;
            }
            (3, _) => {
                windows.into_iter().for_each(platform::minimize);
                return;
            }
            // A pin must be relaunchable, so it stores the launch target.
            (4, None) if !target.is_empty() => {
                self.settings.pinned.push(PinnedApp { id: target.into(), name: name.into() });
            }
            (5, Some(i)) => {
                self.settings.pinned.remove(i);
            }
            (6, Some(i)) if i > 0 => self.settings.pinned.swap(i, i - 1),
            (7, Some(i)) if i + 1 < self.settings.pinned.len() => self.settings.pinned.swap(i, i + 1),
            _ => return,
        }
        self.store_settings();
        self.rebuild_rows(true);
        self.render_panel();
    }
}
