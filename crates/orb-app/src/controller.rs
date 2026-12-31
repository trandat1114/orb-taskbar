//! Wires windows, hooks and services to the state machine.

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::storage::Folders;
use orb_core::geometry::{Point, Rect};
use orb_core::input::{ClickDrag, Hotkey, PressResult};
use orb_core::layout::{PositionBook, clamp_to_desktop, snap};
use orb_core::state::{OrbState, StateMachine, Trigger};
use orb_core::system::{Monitor, WindowId};
use orb_game_guard::Guard;
use orb_launcher::{Recent, RecentList};
use orb_platform_windows::{
    self as platform, Event, Hook, HookKind, MenuEntry, Target, Window, WindowKind,
};
use orb_settings::{Animation, Settings};

use crate::graphics::Graphics;
use crate::panel::PanelHost;
use crate::taskbar;
use crate::worker::{Done, Worker};

pub mod timer {
    pub const GAME_DEBOUNCE: usize = 1;
    pub const GAME_SETTLE: usize = 2;
    pub const GAME_WATCH: usize = 3;
    pub const LIST_REFRESH: usize = 4;
    pub const CLOCK: usize = 5;
}

const SEARCH_HOTKEY_ID: i32 = 1;
const FIRST_APP_ID: i32 = 2;

pub struct Controller {
    pub(crate) folders: Folders,
    pub(crate) startup_command: String,
    pub(crate) settings: Settings,
    settings_stamp: Option<SystemTime>,
    pub(crate) safe_mode: bool,
    pub(crate) keep_open: bool,
    machine: StateMachine,
    book: PositionBook,
    pub(crate) recent: RecentList,
    pub(crate) graphics: Graphics,
    _controller_window: Window,
    pub(crate) orb: Window,
    pub(crate) panel: PanelHost,
    pub(crate) worker: Worker,
    guard: Guard,
    press: ClickDrag,
    grab: (f32, f32),
    drag_monitors: Vec<Monitor>,
    pub(crate) last_app_window: Option<WindowId>,
    /// What had the keyboard when the panel opened.
    pub(crate) return_to: Option<WindowId>,
    /// The input language was switched inside the panel.
    pub(crate) language_in_panel: bool,
    hotkeys: Vec<i32>,
    pub(crate) hotkey_problem: Option<String>,
    _hooks: Vec<Hook>,
    _fullscreen_watch: Option<platform::FullscreenWatch>,
    _status_watch: platform::StatusWatch,
    user_hidden: bool,
    /// Present exactly while the user has hidden the orb.
    tray: Option<platform::TrayIcon>,
    taskbar_watch: Option<Hook>,
    taskbar_guarded: bool,
    pub(crate) quit: bool,
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Controller {
    pub fn new(
        folders: &Folders,
        title: &str,
        safe_mode: bool,
        keep_open: bool,
    ) -> anyhow::Result<Self> {
        // The controller window must exist first: timers, hotkeys and the worker post to it.
        let controller_window = Window::create(WindowKind::Controller, title)?;
        let settings_path = folders.settings.join("settings.json");
        let settings = if safe_mode {
            // Safe defaults for this run; the user's file is left untouched.
            Settings {
                animation: Animation::Static,
                ..Settings::default()
            }
        } else {
            orb_settings::load::<Settings>(&settings_path).normalized()
        };
        Ok(Self {
            folders: folders.clone(),
            startup_command: String::new(),
            settings_stamp: modified(&settings_path),
            settings,
            safe_mode,
            keep_open,
            machine: StateMachine::default(),
            book: orb_settings::load(&folders.local.join("position.json")),
            recent: orb_settings::load(&folders.local.join("recent.json")),
            graphics: Graphics::new()?,
            orb: Window::create(WindowKind::Orb, "Orb")?,
            panel: PanelHost::new(orb_settings::load(&folders.local.join("apps.json"))),
            worker: Worker::start(platform::Waker::current())?,
            _controller_window: controller_window,
            guard: Guard::default(),
            press: ClickDrag::default(),
            grab: (0.0, 0.0),
            drag_monitors: Vec::new(),
            last_app_window: None,
            return_to: None,
            language_in_panel: false,
            hotkeys: Vec::new(),
            hotkey_problem: None,
            _hooks: Vec::new(),
            _fullscreen_watch: None,
            _status_watch: platform::StatusWatch::new(),
            user_hidden: false,
            tray: None,
            taskbar_watch: None,
            taskbar_guarded: false,
            quit: false,
        })
    }

    pub fn start(&mut self) -> anyhow::Result<()> {
        self.register_hotkeys();
        self.place_orb();
        self.orb.show();
        // All that listens while collapsed; each one is event driven.
        self._hooks = vec![
            Hook::new(HookKind::Foreground),
            Hook::new(HookKind::Minimize),
        ];
        self._fullscreen_watch = Some(platform::FullscreenWatch::new(&self._controller_window));
        if let Some(window) = platform::foreground() {
            self.on_foreground(window);
        }
        self.apply_taskbar();
        self.request_app_index();
        if self.keep_open {
            self.open_search();
        }
        Ok(())
    }

    pub fn shutdown(&mut self) {
        self.taskbar_watch = None;
        self.tray = None;
        taskbar::restore(&self.folders.local);
        self.unregister_hotkeys();
        self.save("recent.json", &self.recent);
    }

    pub(crate) fn save<T: serde::Serialize>(&self, name: &str, value: &T) {
        if let Err(error) = orb_settings::save(&self.folders.local.join(name), value) {
            tracing::warn!(%error, name, "save failed");
        }
    }

    pub(crate) fn settings_path(&self) -> PathBuf {
        self.folders.settings.join("settings.json")
    }

    pub(crate) fn save_settings(&self) {
        if let Err(error) = orb_settings::save(&self.settings_path(), &self.settings) {
            tracing::warn!(%error, "saving the settings failed");
        }
    }

    pub fn state(&self) -> OrbState {
        self.machine.state()
    }

    pub fn registered_hotkeys(&self) -> usize {
        self.hotkeys.len()
    }

    pub fn has_tray_icon(&self) -> bool {
        self.tray.is_some()
    }

    /// Returns `false` to leave the message loop.
    pub fn handle(&mut self, event: Event) -> bool {
        match event {
            Event::PointerDown {
                target: Target::Orb,
                screen,
                ..
            } => {
                self.orb.capture_mouse();
                self.orb_press(screen);
            }
            Event::PointerMove { screen, .. } => self.orb_move(screen),
            Event::PointerUp {
                target: Target::Orb,
                ..
            } => self.orb_release(),
            Event::CaptureLost => self.capture_lost(),
            Event::RightUp {
                target: Target::Orb,
                ..
            } => self.orb_menu(),
            Event::PointerDown { .. } => {}
            Event::PointerUp { local, .. } => self.panel_click(local),
            Event::RightUp { local, .. } => self.panel_context(local),
            Event::Wheel(notches) => self.panel_wheel(notches),
            Event::Key(key) => self.panel_key(key),
            Event::Char(c) => self.panel_char(c),
            Event::Composing(text) => self.panel_compose(&text, false),
            Event::Composed(text) => self.panel_compose(&text, true),
            // A queued deactivation is stale if the panel has been focused again since.
            Event::PanelDeactivated => {
                if !self
                    .panel
                    .window
                    .as_ref()
                    .is_some_and(Window::is_foreground)
                {
                    self.dismiss();
                }
            }
            // Placement handles scale itself, except mid-drag where the position must be kept.
            Event::DpiChanged => {
                if self.state() == OrbState::Dragging {
                    let size = (self.settings.diameter as f32 * self.orb.scale()).round() as i32;
                    self.set_orb_rect(Rect {
                        w: size,
                        h: size,
                        ..self.orb.rect()
                    });
                }
            }
            Event::Hotkey(SEARCH_HOTKEY_ID) => self.toggle_search(),
            Event::Hotkey(id) => self.activate_numbered((id - FIRST_APP_ID) as usize),
            Event::Foreground(window) => self.on_foreground(window),
            Event::FullscreenChanged => platform::set_timer(timer::GAME_DEBOUNCE, 250),
            Event::MinimizeChanged => self.evaluate_game(),
            Event::WindowsChanged => {
                if self.state().is_open() {
                    platform::set_timer(timer::LIST_REFRESH, 200);
                }
            }
            Event::Timer(id) => self.on_timer(id),
            Event::DisplaysChanged => {
                self.dismiss();
                self.place_orb();
            }
            Event::StatusChanged => self.refresh_status(),
            Event::InputLanguageChanged => {
                self.language_in_panel = true;
                self.refresh_status();
            }
            Event::Worker => self.on_worker(),
            Event::ShowRequested | Event::TrayActivate => self.show_orb(),
            Event::TrayMenu(at) => self.tray_menu(at),
            Event::WorkAreaChanged => {
                if self.state() != OrbState::Dragging {
                    self.place_orb();
                }
            }
            Event::TaskbarShown => {
                if self.settings.hide_taskbar {
                    platform::hide_taskbar();
                }
            }
            Event::ShellRestarted => self.on_shell_restarted(),
            Event::Quit => self.quit = true,
        }
        !self.quit
    }

    fn on_timer(&mut self, id: usize) {
        match id {
            timer::GAME_DEBOUNCE | timer::GAME_SETTLE => {
                platform::stop_timer(id);
                self.evaluate_game();
            }
            timer::GAME_WATCH => self.evaluate_game(),
            timer::LIST_REFRESH => {
                platform::stop_timer(id);
                self.refresh_windows();
            }
            timer::CLOCK => {
                self.refresh_status();
                self.schedule_clock();
            }
            _ => platform::stop_timer(id),
        }
    }

    /// One shot to the next minute boundary; only armed while the panel is visible.
    pub(crate) fn schedule_clock(&self) {
        if !self.state().is_open() {
            platform::stop_timer(timer::CLOCK);
            return;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        platform::set_timer(timer::CLOCK, 60_050 - (now % 60_000) as u32);
    }

    fn on_worker(&mut self) {
        let mut redraw = false;
        while let Some(done) = self.worker.try_receive() {
            match done {
                Done::Apps(apps) if !apps.is_empty() => {
                    self.save("apps.json", &apps);
                    self.panel.set_installed(apps);
                    if self.state().is_open() {
                        self.rebuild_rows(true);
                    }
                    redraw = true;
                }
                Done::Apps(_) => self.panel.index_failed(),
                Done::Files(items) => {
                    self.panel.set_files(items);
                    if self.state().is_open() {
                        self.rebuild_rows(true);
                        redraw = true;
                    }
                }
                Done::Icon(source, image) => {
                    self.graphics.store_icon(source, image);
                    redraw = true;
                }
            }
        }
        if redraw {
            self.render_panel();
        }
    }

    // ---- state ----

    pub fn fire(&mut self, trigger: Trigger) {
        let Some((from, to)) = self.machine.fire(trigger) else {
            return;
        };
        if from.is_open() && !to.is_open() {
            self.close_panel();
        }
        if to == OrbState::GamingHidden {
            platform::close_menu();
            // Nothing may reach us while a game has the keyboard.
            self.unregister_hotkeys();
            self.press.up();
            Window::release_mouse();
            self.orb.hide();
        } else if from == OrbState::GamingHidden {
            self.place_orb();
            if !self.user_hidden {
                self.orb.show();
            }
            self.register_hotkeys();
        } else if !from.is_open() && to.is_open() {
            self.open_panel();
        }
    }

    pub fn open_search(&mut self) {
        let started = Instant::now();
        let was_open = self.state().is_open();
        self.fire(Trigger::SearchHotkey);
        if was_open {
            self.focus_search();
        } else if self.state().is_open() {
            tracing::info!(
                milliseconds = started.elapsed().as_secs_f64() * 1000.0,
                "panel opened"
            );
        }
    }

    pub fn dismiss(&mut self) {
        if !self.keep_open {
            self.fire(Trigger::Dismiss);
        }
    }

    /// Closes the panel at the user's request and hands the keyboard back.
    pub(crate) fn cancel(&mut self) {
        if self
            .panel
            .window
            .as_ref()
            .is_some_and(Window::is_foreground)
            && let Some(window) = self.return_to
        {
            platform::activate(window);
        }
        self.dismiss();
    }

    /// The shortcut opens search; pressed again it puts everything away, the orb included
    /// unless it stands in for the taskbar.
    fn toggle_search(&mut self) {
        if self.state().is_open() {
            self.cancel();
            self.set_orb_hidden(!self.settings.hide_taskbar);
        } else if self.state() != OrbState::GamingHidden {
            self.show_orb();
            self.open_search();
        }
    }

    // ---- orb pointer ----

    fn animated(&self) -> bool {
        self.settings.animation != Animation::Static && !self.reduced_motion()
    }

    pub(crate) fn reduced_motion(&self) -> bool {
        self.settings.reduced_motion || !platform::animations_enabled()
    }

    fn pulse(&mut self, pressed: bool) {
        let animated = self.animated();
        if let Some(surface) = &self.graphics.orb
            && let Err(error) = self.graphics.compositor.press(surface, pressed, animated)
        {
            tracing::warn!(%error, "press animation failed");
        }
    }

    pub fn orb_press(&mut self, screen: Point) {
        self.press
            .down(screen, platform::drag_threshold(self.orb.scale()));
        self.pulse(true);
    }

    pub fn orb_move(&mut self, screen: Point) {
        if !self.press.is_pressed() {
            return;
        }
        if self.press.moved(screen) {
            self.pulse(false);
            self.begin_drag(self.press.origin());
        }
        if self.press.is_dragging() {
            self.drag_to(screen);
        }
    }

    pub fn orb_release(&mut self) {
        let was_dragging = self.press.is_dragging();
        let result = self.press.up();
        Window::release_mouse();
        if !was_dragging && result != PressResult::None {
            self.pulse(false);
        }
        match result {
            PressResult::Click if self.state().is_open() => self.cancel(),
            PressResult::Click => self.fire(Trigger::Click),
            PressResult::DragEnd => self.end_drag(),
            PressResult::None => {}
        }
    }

    /// Capture was taken away: finish a drag, but never treat it as a click.
    fn capture_lost(&mut self) {
        if !self.press.is_pressed() {
            return;
        }
        if self.press.up() == PressResult::DragEnd {
            self.end_drag();
        } else {
            self.pulse(false);
        }
    }

    fn begin_drag(&mut self, origin: Point) {
        self.fire(Trigger::DragStart);
        self.drag_monitors = platform::monitors();
        let rect = self.orb.rect();
        // A fraction of the size survives a DPI change between monitors.
        self.grab = (
            (origin.x - rect.x) as f32 / rect.w as f32,
            (origin.y - rect.y) as f32 / rect.h as f32,
        );
    }

    fn drag_to(&mut self, cursor: Point) {
        if self.state() != OrbState::Dragging {
            return;
        }
        let rect = self.orb.rect();
        let moved = Rect {
            x: cursor.x - (self.grab.0 * rect.w as f32).round() as i32,
            y: cursor.y - (self.grab.1 * rect.h as f32).round() as i32,
            ..rect
        };
        let moved = clamp_to_desktop(moved, &self.drag_monitors);
        self.orb.move_to(Point::new(moved.x, moved.y));
    }

    fn end_drag(&mut self) {
        if self.state() != OrbState::Dragging {
            return;
        }
        let monitors = platform::monitors();
        let rect = clamp_to_desktop(self.orb.rect(), &monitors);
        if let Some(monitor) = Monitor::nearest(&monitors, rect.center()) {
            let size = (self.settings.diameter as f32 * monitor.scale).round() as i32;
            let sized = Rect {
                w: size,
                h: size,
                ..rect
            }
            .clamp_into(monitor.work);
            let snapped = snap(
                sized,
                monitor.work,
                self.settings.snap_edges,
                self.settings.snap_corners,
                (self.settings.snap_distance as f32 * monitor.scale).round() as i32,
            );
            self.set_orb_rect(snapped);
            self.book.record(monitor, snapped);
            self.save("position.json", &self.book);
        }
        self.fire(Trigger::DragEnd);
    }

    // ---- position and settings ----

    fn set_orb_rect(&mut self, rect: Rect) {
        self.orb.set_rect(rect);
        self.orb.set_circular(rect.w);
        self.graphics.draw_orb(&self.orb, &self.settings);
    }

    pub fn place_orb(&mut self) {
        let monitors = platform::monitors();
        let Some(monitor) = self.book.choose(&monitors) else {
            return;
        };
        let rect = self.book.resolve(monitor, self.settings.diameter);
        self.set_orb_rect(rect);
    }

    pub(crate) fn move_to_next_monitor(&mut self) {
        let monitors = platform::monitors();
        let current = platform::window_monitor_id(&self.orb);
        let index = monitors.iter().position(|m| m.id == current).unwrap_or(0);
        let Some(next) = monitors.get((index + 1) % monitors.len().max(1)) else {
            return;
        };
        let rect = self.book.resolve(next, self.settings.diameter); // its own saved spot
        self.book.record(next, rect);
        self.save("position.json", &self.book);
        self.set_orb_rect(rect);
    }

    pub(crate) fn reset_position(&mut self) {
        self.book = PositionBook::default();
        self.save("position.json", &self.book);
        self.place_orb();
    }

    /// Applies the current settings to everything that depends on them.
    pub(crate) fn apply_settings(&mut self) {
        self.place_orb();
        if self.state() != OrbState::GamingHidden {
            self.register_hotkeys();
        }
        self.apply_taskbar();
    }

    // ---- taskbar ----

    fn apply_taskbar(&mut self) {
        if !self.settings.hide_taskbar {
            self.taskbar_watch = None;
            taskbar::restore(&self.folders.local);
            return;
        }
        // Never hide what could not be put back.
        if let Err(error) =
            orb_recovery::remember_taskbar(&self.folders.local, platform::taskbar_autohides())
        {
            tracing::warn!(%error, "taskbar left visible");
            return;
        }
        if !self.taskbar_guarded {
            match taskbar::start_guard(&self.folders.local) {
                Ok(()) => self.taskbar_guarded = true,
                Err(error) => tracing::warn!(%error, "no taskbar guard"),
            }
        }
        self.show_orb();
        platform::hide_taskbar();
        self.taskbar_watch = Some(Hook::new(HookKind::Taskbar));
    }

    fn on_shell_restarted(&mut self) {
        self._fullscreen_watch = None;
        self._fullscreen_watch = Some(platform::FullscreenWatch::new(&self._controller_window));
        if self.user_hidden {
            self.set_orb_hidden(true);
        }
        self.apply_taskbar();
    }

    pub(crate) fn store_settings(&mut self) {
        self.safe_mode = false; // an explicit change replaces the file
        self.save_settings();
        self.settings_stamp = modified(&self.settings_path());
        self.apply_settings();
    }

    /// Picks up hand edits of settings.json; checked when the panel opens, never polled.
    pub(crate) fn reload_settings_if_changed(&mut self) {
        let path = self.settings_path();
        let stamp = modified(&path);
        if stamp == self.settings_stamp || self.safe_mode {
            return;
        }
        self.settings_stamp = stamp;
        self.settings = orb_settings::load::<Settings>(&path).normalized();
        self.apply_settings();
    }

    fn register_hotkeys(&mut self) {
        self.unregister_hotkeys();
        self.hotkey_problem = None;
        if let Some(search) = Hotkey::parse(&self.settings.search_hotkey) {
            if platform::register_hotkey(SEARCH_HOTKEY_ID, search) {
                self.hotkeys.push(SEARCH_HOTKEY_ID);
            } else {
                let problem = format!(
                    "{} is already used by another program.",
                    self.settings.search_hotkey
                );
                tracing::warn!("{problem}");
                self.hotkey_problem = Some(problem);
            }
        }
        if !self.settings.app_hotkeys {
            return;
        }
        for number in 1..=9 {
            let id = FIRST_APP_ID + number - 1;
            let gesture = format!("{}+{number}", self.settings.app_modifiers);
            match Hotkey::parse(&gesture) {
                Some(hotkey) if platform::register_hotkey(id, hotkey) => self.hotkeys.push(id),
                _ => tracing::warn!("app shortcut {gesture} is unavailable"),
            }
        }
    }

    fn unregister_hotkeys(&mut self) {
        for id in self.hotkeys.drain(..) {
            platform::unregister_hotkey(id);
        }
    }

    // ---- foreground and gaming ----

    fn on_foreground(&mut self, window: WindowId) {
        self.evaluate_game();
        platform::set_timer(timer::GAME_SETTLE, 1500); // some games go fullscreen late
        if self.state() == OrbState::GamingHidden {
            return;
        }
        let Some(snapshot) = platform::describe_window(window) else {
            return;
        };
        self.last_app_window = Some(window);
        let (key, name, target) = self.panel.identifier.identify(&snapshot);
        if !target.is_empty() {
            self.panel.remember(&key);
            self.recent.touch(Recent { key, name, target });
        }
    }

    fn evaluate_game(&mut self) {
        let foreground = platform::foreground().map(|w| (w, platform::foreground_facts(w)));
        let orb_monitor = platform::window_monitor_id(&self.orb);
        let update = self.guard.update(
            &self.settings,
            foreground
                .as_ref()
                .map(|(w, (facts, monitor))| (*w, facts, monitor.as_str())),
            &orb_monitor,
            platform::still_fullscreen,
        );
        if update.watch {
            platform::set_timer(timer::GAME_WATCH, 2000);
        } else {
            platform::stop_timer(timer::GAME_WATCH);
        }
        if let Some(hide) = update.changed {
            self.on_game(hide);
        }
    }

    pub fn on_game(&mut self, hide: bool) {
        self.fire(if hide {
            Trigger::GameEntered
        } else {
            Trigger::GameExited
        });
    }

    // ---- menu and visibility ----

    pub(crate) fn toggle_orb(&mut self) {
        // With the taskbar gone the orb is the only way in, so it stays.
        self.set_orb_hidden(!self.user_hidden && !self.settings.hide_taskbar);
    }

    fn show_orb(&mut self) {
        if self.user_hidden {
            self.set_orb_hidden(false);
        }
    }

    fn set_orb_hidden(&mut self, hidden: bool) {
        self.user_hidden = hidden;
        self.tray = None;
        if hidden {
            self.orb.hide();
            self.tray = platform::TrayIcon::new(&self._controller_window, "Orb Taskbar");
        } else if self.state() != OrbState::GamingHidden {
            self.orb.show();
        }
    }

    fn tray_menu(&mut self, at: Point) {
        if self.state() == OrbState::GamingHidden {
            return;
        }
        let entry = |id, label: &str| MenuEntry {
            id,
            label: label.into(),
            checked: false,
        };
        let entries = [
            entry(1, "Show orb"),
            entry(2, "Search"),
            entry(3, "Settings…"),
            MenuEntry::default(),
            entry(4, "Exit"),
        ];
        match platform::show_menu(&self._controller_window, &entries, at) {
            Some(1) => self.show_orb(),
            Some(2) => self.open_search(),
            Some(3) => self.open_settings(),
            Some(4) => self.quit = true,
            _ => {}
        }
    }

    fn orb_menu(&mut self) {
        let entry = |id, label: &str, checked| MenuEntry {
            id,
            label: label.into(),
            checked,
        };
        let separator = MenuEntry::default;
        let mut entries = vec![entry(1, "Search", false), separator()];
        if platform::monitors().len() > 1 {
            entries.push(entry(2, "Move to next monitor", false));
        }
        entries.extend([
            entry(3, "Reset position", false),
            entry(4, "Snap to edges", self.settings.snap_edges),
            entry(5, "Reduced motion", self.settings.reduced_motion),
            separator(),
            entry(6, "Settings…", false),
            entry(8, "Exit", false),
        ]);
        if !self.settings.hide_taskbar {
            entries.insert(entries.len() - 1, entry(7, "Hide orb", false));
        }
        match platform::show_menu(&self.orb, &entries, platform::cursor()) {
            Some(1) => self.open_search(),
            Some(2) => self.move_to_next_monitor(),
            Some(3) => self.reset_position(),
            Some(4) => {
                self.settings.snap_edges = !self.settings.snap_edges;
                self.store_settings();
            }
            Some(5) => {
                self.settings.reduced_motion = !self.settings.reduced_motion;
                self.store_settings();
            }
            Some(6) => self.open_settings(),
            Some(7) => self.toggle_orb(),
            Some(8) => self.quit = true,
            _ => {}
        }
    }
}
