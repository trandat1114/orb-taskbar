//! The expanded panel: builds rows from the cached sources and executes selections.

use std::time::{Duration, Instant};

use orb_core::geometry::{Point, Rect};
use orb_core::input::Key;
use orb_core::layout::{Direction, place_panel};
use orb_core::search::{Action, Item, ItemKind, search};
use orb_core::state::{OrbState, Trigger};
use orb_core::system::{InstalledApp, Monitor};
use orb_launcher::{app_item, installed_items, shell_source, system_commands, windows_settings};
use orb_platform_windows::{
    self as platform, Hook, HookKind, MenuEntry, TrayApp, VolumeWatch, Window, WindowKind,
};
use orb_renderer::open_transition;
use orb_settings::{ActiveClick, Animation, FIELDS, FieldKind, PinnedApp};
use orb_ui::{
    Calendar, Command, Control, HEIGHT, Mode, Panel, Row, SEARCH, StatusTarget, Tab, WIDTH,
};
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
    /// Running apps in the order they appeared, so their numbers stay put.
    order: Vec<String>,
    /// Running programs with a tray icon and where their picture is cached; read on demand.
    tray: Vec<(TrayApp, String)>,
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
            order: Vec::new(),
            tray: Vec::new(),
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

    pub(crate) fn remember(&mut self, key: &str) {
        if !self.order.iter().any(|k| k.eq_ignore_ascii_case(key)) {
            self.order.push(key.to_string());
        }
    }

    /// Forgets closed apps and lists the rest as a taskbar would: oldest first.
    fn keep_order(&mut self) {
        let groups = &self.groups;
        self.order
            .retain(|key| groups.iter().any(|g| g.key.eq_ignore_ascii_case(key)));
        for index in 0..self.groups.len() {
            let key = self.groups[index].key.clone();
            self.remember(&key);
        }
        let order = &self.order;
        self.groups
            .sort_by_cached_key(|g| order.iter().position(|k| k.eq_ignore_ascii_case(&g.key)));
    }

    fn group(&self, key: &str) -> Option<&AppGroup> {
        self.groups.iter().find(|g| g.key.eq_ignore_ascii_case(key))
    }
}

fn stale(stamp: Option<Instant>, age: Duration) -> bool {
    stamp.is_none_or(|s| s.elapsed() > age)
}

impl Controller {
    fn read_windows(&mut self) {
        self.panel.groups = self.panel.identifier.group(platform::enumerate_windows());
        if self.settings.app_hotkeys {
            self.panel.keep_order();
        }
    }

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
        } else if !self.panel.scanning && stale(self.panel.scanned, FILES_STALE) && !self.safe_mode
        {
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
        // Where the keyboard goes back to if the panel is closed without choosing anything.
        self.return_to = platform::foreground()
            .filter(|w| !platform::is_own_window(*w))
            .or(self.last_app_window);
        self.language_in_panel = false;
        self.panel.model.reset();
        self.panel.model.status = platform::read_status(self.last_app_window);
        self.read_windows();
        self.rebuild_rows(false);

        let orb = self.orb.rect();
        let monitors = platform::monitors();
        let Some(monitor) = Monitor::nearest(&monitors, orb.center()) else {
            return;
        };
        // Shrinks as a whole on work areas too small for the design size.
        let work = monitor.work;
        let scale = monitor
            .scale
            .min(work.w as f32 / WIDTH)
            .min(work.h as f32 / HEIGHT);
        let size = (
            (WIDTH * scale).round() as i32,
            (HEIGHT * scale).round() as i32,
        );
        let (rect, direction) = place_panel(orb, size, work, (8.0 * scale).round() as i32);
        self.panel.scale = scale;
        self.panel.size = (rect.w as u32, rect.h as u32);
        if let Some(window) = &self.panel.window {
            window.set_rect(rect);
            let pixels = |v: f32| (v * scale).round() as i32;
            window.set_text_field(Rect::new(
                pixels(SEARCH.x),
                pixels(SEARCH.y),
                pixels(SEARCH.w),
                pixels(SEARCH.h),
            ));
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
        let transition = open_transition(
            self.settings.animation != Animation::Static,
            self.reduced_motion(),
        );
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
        let Some(window) = &self.panel.window else {
            return;
        };
        let scene = self.panel.model.scene(&theme(&self.settings));
        for source in self
            .graphics
            .draw_panel(window, self.panel.size, self.panel.scale, &scene)
        {
            self.worker.send(Job::Icon(source));
        }
    }

    pub(crate) fn focus_search(&mut self) {
        if let Some(window) = &self.panel.window {
            window.show_focused();
        }
        self.panel.model.show(Tab::Apps);
        self.rebuild_rows(false);
        self.render_panel();
    }

    pub(crate) fn refresh_status(&mut self) {
        if !self.state().is_open() {
            return;
        }
        // While the panel is typed in, its own thread has the language just chosen.
        let input = self.last_app_window.filter(|_| !self.language_in_panel);
        let status = platform::read_status(input);
        if status != self.panel.model.status {
            self.panel.model.status = status;
            if matches!(self.panel.model.mode, Mode::Status(_)) {
                self.rebuild_rows(true);
            }
            self.render_panel();
        }
    }

    pub(crate) fn refresh_windows(&mut self) {
        if !self.state().is_open() {
            return;
        }
        self.read_windows();
        self.rebuild_rows(true);
        self.render_panel();
    }

    // ---- rows ----

    fn app_row(&self, key: &str, name: &str, target: &str, kind: ItemKind) -> Item {
        let mut item = app_item(key, name, target, kind);
        let Some(group) = self.panel.group(key) else {
            return item;
        };
        item.running = true;
        item.windows = group.windows.len();
        item.active = group
            .windows
            .iter()
            .any(|w| Some(w.id) == self.last_app_window);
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
        self.settings
            .pinned
            .iter()
            .map(|p| self.app_row(&p.id, &p.name, &p.id, ItemKind::Pinned))
            .collect()
    }

    fn running_rows(&self) -> Vec<Item> {
        self.panel
            .groups
            .iter()
            .map(|g| self.app_row(&g.key, &g.name, &g.launch_target, ItemKind::Running))
            .collect()
    }

    /// Pins, then the other running apps: the order of the Apps view and of its numbers.
    fn app_rows(&self) -> (Vec<Item>, Vec<Item>) {
        let running = self.running_rows().into_iter();
        (
            self.pinned_rows(),
            running
                .filter(|i| !self.is_pinned(&i.key["app:".len()..]))
                .collect(),
        )
    }

    fn custom_rows(&self) -> Vec<Item> {
        self.settings
            .commands
            .iter()
            .map(|c| {
                let action = Action::Open {
                    target: c.path.clone(),
                    args: c.arguments.clone(),
                };
                Item::new(
                    format!("cmd:{}", c.name),
                    c.name.clone(),
                    ItemKind::Custom,
                    action,
                )
                .subtitle(c.path.clone())
                .glyph('\u{E756}')
            })
            .collect()
    }

    fn is_pinned(&self, key: &str) -> bool {
        self.settings
            .pinned
            .iter()
            .any(|p| p.id.eq_ignore_ascii_case(key))
    }

    fn tab_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut add = |section, items: Vec<Item>| {
            rows.extend(items.into_iter().map(|item| Row::new(section, item)));
        };
        let system = |prefix: &str| -> Vec<Item> {
            let items = self.panel.system.iter();
            items
                .filter(|i| i.key.starts_with(prefix) && self.offers(i))
                .cloned()
                .collect()
        };

        match self.panel.model.tab() {
            Tab::Apps => {
                let notice = |key: &str, title: &str, text: &str| {
                    Item::new(key, title, ItemKind::System, Action::OpenSettings)
                        .subtitle(text)
                        .glyph('\u{E7BA}')
                };
                let mut attention = Vec::new();
                if self.safe_mode {
                    let text = "Running with defaults after repeated crashes.";
                    attention.push(notice("warn:safe", "Safe mode", text));
                }
                if let Some(problem) = &self.hotkey_problem {
                    attention.push(notice(
                        "warn:hotkey",
                        "Search shortcut unavailable",
                        problem,
                    ));
                }
                add("Attention", attention);
                let (pinned, running) = self.app_rows();
                add("Pinned", pinned);
                add("Running", running);
                if self.settings.app_hotkeys {
                    let apps = rows
                        .iter_mut()
                        .filter(|r| matches!(r.section, "Pinned" | "Running"));
                    for (row, number) in apps.zip(1..=9) {
                        row.number = Some(number);
                    }
                }
            }
            Tab::Recent => {
                let recent = self
                    .recent
                    .0
                    .iter()
                    .filter(|r| !self.is_pinned(&r.key))
                    .take(10);
                add(
                    "Recent",
                    recent
                        .map(|r| self.app_row(&r.key, &r.name, &r.target, ItemKind::Recent))
                        .collect(),
                );
            }
            Tab::Quick => add("Windows settings", self.panel.settings_pages.clone()),
            Tab::System => {
                add("Commands", self.custom_rows());
                add("System", system("sys:"));
                add("Orb", system("orb:"));
            }
            Tab::Tray => add("Tray icons", self.tray_rows()),
            Tab::Settings => return self.settings_rows(),
        }
        rows
    }

    /// Hiding the orb is not on offer while it replaces the taskbar.
    fn offers(&self, item: &Item) -> bool {
        !(self.settings.hide_taskbar && matches!(item.action, Action::ToggleOrb))
    }

    fn load_tray(&mut self) {
        self.panel.tray = platform::tray_apps()
            .into_iter()
            .map(|app| {
                let key = format!("tray:{}", app.path);
                let source = match platform::decode_image(&app.snapshot) {
                    Some(image) => {
                        self.graphics.store_icon(key.clone(), image);
                        key
                    }
                    None => app.path.clone(),
                };
                (app, source)
            })
            .collect();
    }

    fn tray_rows(&self) -> Vec<Item> {
        self.panel
            .tray
            .iter()
            .map(|(app, icon)| {
                let mut windows = self.panel.groups.iter().flat_map(|g| &g.windows);
                let window = windows.find(|w| {
                    w.exe
                        .as_deref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(&app.path))
                });
                // Launching again is how most tray programs are asked to show themselves.
                let action = match window {
                    Some(w) => Action::Window(w.id),
                    None => Action::Open {
                        target: app.path.clone(),
                        args: String::new(),
                    },
                };
                let tip = if app.tip == app.name {
                    ""
                } else {
                    app.tip.as_str()
                };
                let mut item = Item::new(
                    format!("tray:{}", app.path),
                    app.name.clone(),
                    ItemKind::System,
                    action,
                )
                .subtitle(tip)
                .icon(icon.clone());
                item.running = window.is_some();
                item
            })
            .collect()
    }

    fn settings_rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = FIELDS
            .iter()
            .enumerate()
            .map(|(i, name)| Row {
                section: "Settings",
                item: Item::new(
                    format!("set:{i}"),
                    *name,
                    ItemKind::System,
                    Action::Setting(i),
                )
                .subtitle(orb_settings::value(&self.settings, i))
                .glyph('\u{E713}'),
                control: match orb_settings::kind(&self.settings, i) {
                    FieldKind::Number => Control::Stepper,
                    FieldKind::Toggle(on) => Control::Switch(on),
                    FieldKind::Choice => Control::None,
                },
                number: None,
            })
            .collect();
        let startup = platform::startup(&self.startup_command);
        rows.push(Row {
            section: "Settings",
            item: Item::new(
                "set:startup",
                "Start with Windows",
                ItemKind::System,
                Action::Startup,
            )
            .subtitle(match startup {
                platform::Startup::On => "On",
                platform::Startup::Off => "Off",
                platform::Startup::Blocked => "Turned off in Windows; opens Startup apps",
            })
            .glyph('\u{E713}'),
            control: Control::Switch(startup == platform::Startup::On),
            number: None,
        });
        let edit = Item::new(
            "set:file",
            "Edit settings.json",
            ItemKind::System,
            Action::EditSettingsFile,
        )
        .subtitle("Colours, game lists, custom commands")
        .glyph('\u{E70F}');
        let mut restore = Item::new(
            "set:restore",
            "Restore defaults",
            ItemKind::System,
            Action::RestoreDefaults,
        )
        .subtitle("Settings and positions; a .bak copy is kept")
        .glyph('\u{E7A7}');
        restore.confirm = true;
        rows.extend([edit, restore].map(|item| Row::new("Advanced", item)));
        rows
    }

    /// The controls behind a header chip; the last row still leads to the full settings page.
    fn status_rows(&self, target: StatusTarget) -> Vec<Row> {
        let item = |key: String, title: String, action: Action, glyph: char| {
            Item::new(key, title, ItemKind::System, action).glyph(glyph)
        };
        let current = |mut item: Item, on: bool| {
            item.running = on;
            item.active = on;
            item
        };
        let status = &self.panel.model.status;
        let mut rows = Vec::new();
        let (section, page, page_name) = match target {
            StatusTarget::Clock => return rows,
            StatusTarget::Volume => {
                if let Some((level, muted)) = status.volume {
                    let speaker = item("vol".into(), "Volume".into(), Action::Volume, '\u{E767}')
                        .subtitle(format!("{level}%"));
                    let mute = item("mute".into(), "Mute".into(), Action::Mute, '\u{E74F}')
                        .subtitle(if muted { "On" } else { "Off" });
                    rows.push(Row {
                        section: "Speaker",
                        item: speaker,
                        control: Control::Stepper,
                        number: None,
                    });
                    rows.push(Row {
                        section: "Speaker",
                        item: mute,
                        control: Control::Switch(muted),
                        number: None,
                    });
                }
                ("Speaker", "ms-settings:sound", "Sound settings")
            }
            StatusTarget::Language => {
                let input = self.last_app_window.filter(|_| !self.language_in_panel);
                let layout = platform::input_layout(input);
                for language in platform::input_languages() {
                    let entry = item(
                        format!("lang:{}", language.layout),
                        language.name,
                        Action::Language(language.layout),
                        '\u{E765}',
                    );
                    rows.push(Row::new(
                        "Input language",
                        current(entry, language.layout == layout),
                    ));
                }
                (
                    "Input language",
                    "ms-settings:regionlanguage",
                    "Language settings",
                )
            }
            StatusTarget::Network => {
                for network in platform::wifi_networks() {
                    let state = if network.connected {
                        "Connected"
                    } else {
                        "Saved"
                    };
                    let entry = item(
                        format!("wifi:{}", network.profile),
                        network.profile.clone(),
                        Action::Wifi(network.profile),
                        '\u{E701}',
                    )
                    .subtitle(format!("{state} · signal {}%", network.signal));
                    rows.push(Row::new("Wi-Fi", current(entry, network.connected)));
                }
                ("Wi-Fi", "ms-settings:network-status", "Network settings")
            }
            StatusTarget::Battery => {
                for plan in platform::power_plans() {
                    let entry = item(
                        format!("plan:{}", plan.id),
                        plan.name,
                        Action::PowerPlan(plan.id),
                        '\u{E945}',
                    );
                    rows.push(Row::new("Power plan", current(entry, plan.active)));
                }
                ("Power plan", "ms-settings:powersleep", "Power settings")
            }
        };
        let open = Action::Open {
            target: page.into(),
            args: String::new(),
        };
        let mut more = item("page".into(), page_name.into(), open, '\u{E713}');
        if target == StatusTarget::Battery
            && let Some(minutes) = platform::battery_minutes()
        {
            more = more.subtitle(format!(
                "About {} h {} min of battery left",
                minutes / 60,
                minutes % 60
            ));
        }
        rows.push(Row::new(section, more));
        rows
    }

    /// Re-reads what a chip's controls changed; the panel stays open.
    fn reload_status(&mut self) {
        self.refresh_status();
        self.rebuild_rows(true);
    }

    /// Uses only cached sources and the window snapshot: no disk or window scan here.
    pub(crate) fn rebuild_rows(&mut self, keep: bool) {
        let mode = self.panel.model.mode.clone();
        let query = self.panel.model.query().trim().to_string();
        let rows = match &mode {
            Mode::Status(target) => self.status_rows(*target),
            Mode::Windows(key) if self.panel.group(key).is_some() => self
                .panel
                .group(key)
                .map(|g| self.window_rows(g))
                .unwrap_or_default()
                .into_iter()
                .map(|item| Row::new("Windows", item))
                .collect(),
            _ if query.is_empty() => self.tab_rows(),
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
                    .chain(self.panel.system.iter().filter(|i| self.offers(i)))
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
                        Row::new("Results", item)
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

    /// Text from an input method: searched while still being typed.
    pub(crate) fn panel_compose(&mut self, text: &str, finished: bool) {
        if let Some(command) = self.panel.model.compose(text, finished) {
            self.panel_command(command);
        }
    }

    pub(crate) fn panel_wheel(&mut self, notches: f32) {
        self.panel.model.wheel(notches);
        self.render_panel();
    }

    fn to_panel(&self, local: Point) -> (f32, f32) {
        (
            local.x as f32 / self.panel.scale,
            local.y as f32 / self.panel.scale,
        )
    }

    pub(crate) fn panel_click(&mut self, local: Point) {
        let (x, y) = self.to_panel(local);
        if let Some(target) = self.panel.model.status_at(x, y) {
            self.status_click(target);
        } else if let Some(command) = self.panel.model.click(x, y) {
            self.panel_command(command);
        }
    }

    pub(crate) fn panel_context(&mut self, local: Point) {
        let (x, y) = self.to_panel(local);
        if let Some(index) = self.panel.model.row_at(x, y) {
            self.item_menu(index, platform::cursor());
        }
    }

    /// A chip opens its controls; clicking it again goes back.
    pub(crate) fn status_click(&mut self, target: StatusTarget) {
        if self.panel.model.mode == Mode::Status(target) {
            self.panel.model.show(self.panel.model.tab());
        } else {
            self.panel.model.show_status(target);
            if target == StatusTarget::Clock {
                let today = platform::today();
                let title = platform::month_title(today.0, today.1);
                self.panel.model.calendar = Calendar {
                    year: today.0,
                    month: today.1,
                    today,
                    title,
                };
            }
        }
        self.rebuild_rows(false);
        self.render_panel();
    }

    fn panel_command(&mut self, command: Command) {
        match command {
            Command::QueryChanged => {
                self.panel.model.mode = Mode::Browse;
                let empty = self.panel.model.query().trim().is_empty();
                self.fire(if empty {
                    Trigger::QueryCleared
                } else {
                    Trigger::QueryEntered
                });
                self.rebuild_rows(false);
            }
            Command::Invoke(index) => {
                if let Some(row) = self.panel.model.rows().get(index) {
                    let action = row.item.action.clone();
                    self.execute(action);
                }
            }
            Command::Adjust(index, step) => match self
                .panel
                .model
                .rows()
                .get(index)
                .map(|r| r.item.action.clone())
            {
                Some(Action::Setting(field)) => {
                    orb_settings::adjust(&mut self.settings, field, step);
                    self.store_settings();
                    self.rebuild_rows(true);
                }
                Some(Action::Startup) => self.toggle_startup(),
                Some(Action::Volume) => {
                    platform::change_volume(step * 5);
                    self.reload_status();
                }
                Some(Action::Mute) => {
                    platform::toggle_mute();
                    self.reload_status();
                }
                _ => {}
            },
            Command::Month(step) => {
                let calendar = &mut self.panel.model.calendar;
                calendar.shift(step);
                calendar.title = platform::month_title(calendar.year, calendar.month);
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
            Command::Show(tab) => {
                self.panel.model.show(tab);
                if tab == Tab::Tray {
                    self.load_tray();
                }
                self.rebuild_rows(false);
            }
            Command::Dismiss => self.cancel(),
            Command::Paste => {
                if let Some(text) = platform::clipboard_text()
                    && let Some(changed) = self
                        .panel
                        .model
                        .insert(text.lines().next().unwrap_or_default())
                {
                    self.panel_command(changed);
                }
            }
            Command::Redraw => {}
        }
        self.render_panel();
    }

    // ---- actions ----

    fn toggle_startup(&mut self) {
        let command = &self.startup_command;
        let done = match platform::startup(command) {
            platform::Startup::On => platform::set_startup(command, false),
            platform::Startup::Off => platform::set_startup(command, true),
            // The user said no in Windows; only they can undo that, and only there.
            platform::Startup::Blocked => platform::open("ms-settings:startupapps", ""),
        };
        if !done {
            tracing::warn!("could not change starting with Windows");
        }
        self.rebuild_rows(true);
    }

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
            Action::Startup => {
                self.toggle_startup();
                return;
            }
            Action::OpenSettings => {
                self.open_settings();
                return;
            }
            Action::EditSettingsFile => {
                let path = self.settings_path();
                if !path.exists() {
                    self.save_settings();
                }
                platform::open("notepad.exe", &format!("\"{}\"", path.display()));
            }
            Action::RestoreDefaults => {
                let folders = &self.folders;
                if let Err(error) =
                    orb_recovery::restore_defaults(&folders.settings, &folders.local)
                {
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
            // Header controls act in place.
            Action::Volume => return,
            Action::Mute => {
                platform::toggle_mute();
                self.reload_status();
                return;
            }
            Action::Language(layout) => {
                platform::set_input_language(layout, self.return_to);
                self.language_in_panel = true;
                self.reload_status();
                return;
            }
            Action::Wifi(profile) => {
                if !platform::wifi_connect(&profile) {
                    tracing::warn!(profile, "could not connect");
                }
                return;
            }
            Action::PowerPlan(id) => {
                if !platform::set_power_plan(id) {
                    tracing::warn!("could not switch the power plan");
                }
                self.reload_status();
                return;
            }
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
        self.panel.model.show(Tab::Settings);
        self.rebuild_rows(false);
        self.render_panel();
    }

    fn activate_app(&mut self, key: &str, target: &str) {
        let windows = self
            .panel
            .group(key)
            .map(|g| g.windows.as_slice())
            .unwrap_or_default();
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

    pub(crate) fn activate_numbered(&mut self, index: usize) {
        self.read_windows();
        let (pinned, running) = self.app_rows();
        let Some(item) = pinned.into_iter().chain(running).nth(index) else {
            return;
        };
        let Action::App { key, target, .. } = item.action else {
            return;
        };
        self.activate_app(&key, &target);
        self.fire(Trigger::Dismiss);
    }

    fn item_menu(&mut self, index: usize, at: Point) {
        let Some(item) = self.panel.model.rows().get(index).map(|r| r.item.clone()) else {
            return;
        };
        let entry = |id, label: &str| MenuEntry {
            id,
            label: label.into(),
            checked: false,
        };
        let mut entries = Vec::new();
        match &item.action {
            Action::Window(_) => entries.extend([entry(1, "Switch to"), entry(3, "Minimize")]),
            Action::App { key, .. } => {
                let running = self.panel.group(key).is_some();
                entries.push(entry(2, if running { "Open new instance" } else { "Open" }));
                if running {
                    entries.extend([
                        entry(1, "Restore / activate"),
                        entry(3, "Minimize all windows"),
                    ]);
                }
                match self
                    .settings
                    .pinned
                    .iter()
                    .position(|p| p.id.eq_ignore_ascii_case(key))
                {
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
        let Some(window) = &self.panel.window else {
            return;
        };
        let Some(chosen) = platform::show_menu(window, &entries, at) else {
            return;
        };

        match (&item.action, chosen) {
            (Action::Window(window), 1) => {
                platform::activate(*window);
                self.fire(Trigger::Dismiss);
            }
            (Action::Window(window), 3) => {
                self.return_to = None;
                platform::minimize(*window);
            }
            (Action::App { key, name, target }, choice) => self.app_menu(choice, key, name, target),
            _ => {}
        }
    }

    fn app_menu(&mut self, choice: u32, key: &str, name: &str, target: &str) {
        let windows: Vec<_> = self
            .panel
            .group(key)
            .map(|g| g.windows.iter().map(|w| w.id).collect())
            .unwrap_or_default();
        let position = self
            .settings
            .pinned
            .iter()
            .position(|p| p.id.eq_ignore_ascii_case(key));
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
                self.return_to = None;
                windows.into_iter().for_each(platform::minimize);
                return;
            }
            // A pin must be relaunchable, so it stores the launch target.
            (4, None) if !target.is_empty() => {
                self.settings.pinned.push(PinnedApp {
                    id: target.into(),
                    name: name.into(),
                });
            }
            (5, Some(i)) => {
                self.settings.pinned.remove(i);
            }
            (6, Some(i)) if i > 0 => self.settings.pinned.swap(i, i - 1),
            (7, Some(i)) if i + 1 < self.settings.pinned.len() => {
                self.settings.pinned.swap(i, i + 1)
            }
            _ => return,
        }
        self.store_settings();
        self.rebuild_rows(true);
        self.render_panel();
    }
}
