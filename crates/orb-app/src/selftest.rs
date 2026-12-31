//! `--selftest <dir>` drives the real windows through the application's own handlers
//! without synthesising global input. Run it twice with one `--data-dir` to check that
//! the position survives a restart.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use orb_core::geometry::Point;
use orb_core::input::Key;
use orb_core::search::Action;
use orb_core::state::{OrbState, Trigger};
use orb_core::system::Monitor;
use orb_platform_windows::{self as platform, render_png};
use orb_renderer::orb_scene;
use orb_ui::{Control, Mode};

use crate::controller::Controller;
use crate::graphics::theme;

#[derive(Default)]
struct Report {
    text: String,
    failures: u32,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Debug) {
        self.failures += u32::from(!ok);
        let _ = writeln!(
            self.text,
            "{}  {name}  [{detail:?}]",
            if ok { "PASS" } else { "FAIL" }
        );
    }
}

fn pause(app: &mut Controller) {
    platform::pump(Duration::from_millis(450), |event| {
        // Focus changes made by the user during the test must not close what is being checked.
        matches!(
            event,
            platform::Event::PanelDeactivated | platform::Event::Foreground(_)
        ) || app.handle(event)
    });
}

fn panel_visible(app: &Controller) -> bool {
    app.panel.window.as_ref().is_some_and(|w| w.is_visible())
}

fn save_panel(app: &Controller, path: &Path) -> anyhow::Result<()> {
    let scale = app.panel.scale;
    let size = (
        (orb_ui::WIDTH * scale) as u32,
        (orb_ui::HEIGHT * scale) as u32,
    );
    render_png(
        &app.panel.model.scene(&theme(&app.settings)),
        size,
        scale,
        &app.graphics.icons,
        path,
    )
}

/// Opens every header chip. Changes the volume and the input language, then puts them back;
/// never touches the network or the power plan.
fn status_views(app: &mut Controller, output: &Path, report: &mut Report) -> anyhow::Result<()> {
    use orb_ui::StatusTarget::{Battery, Clock, Language, Network, Volume};
    for target in [Clock, Network, Volume, Battery, Language] {
        app.status_click(target);
        pause(app);
        let titles: Vec<String> = app
            .panel
            .model
            .rows()
            .iter()
            .map(|r| r.item.title.clone())
            .collect();
        let open = app.panel.model.mode == Mode::Status(target) && panel_visible(app);
        report.check(
            "chip opens its controls",
            open && (target == Clock || !titles.is_empty()),
            (target, &titles),
        );
        save_panel(app, &output.join(format!("status-{target:?}.png")))?;

        if target == Clock {
            let month = app.panel.model.calendar.month;
            app.panel_key(Key::Right);
            report.check(
                "calendar moves a month",
                app.panel.model.calendar.month != month,
                month,
            );
        }
        if target == Volume
            && let Some((level @ 5.., muted)) = app.panel.model.status.volume
            && !muted
        {
            app.panel_key(Key::Left);
            pause(app);
            let lower = app.panel.model.status.volume;
            app.panel_key(Key::Right);
            pause(app);
            let back = app.panel.model.status.volume;
            let ok = lower.is_some_and(|v| v.0 < level) && back == Some((level, false));
            report.check("volume steps down and back", ok, (level, lower, back));
        }
        if target == Language && titles.len() > 2 {
            let before = app.panel.model.status.language.clone();
            let original = app
                .panel
                .model
                .rows()
                .iter()
                .position(|r| r.item.active)
                .unwrap_or(0);
            let other = usize::from(original == 0);
            select(app, other);
            pause(app);
            let after = app.panel.model.status.language.clone();
            report.check(
                "a language is chosen from the list",
                after != before,
                (&before, &after),
            );
            select(app, original);
            pause(app);
        }
        app.status_click(target);
        report.check(
            "the chip closes them",
            app.panel.model.mode == Mode::Browse,
            target,
        );
    }
    Ok(())
}

/// Presses Enter on row `index`, getting there with the arrow keys.
fn select(app: &mut Controller, index: usize) {
    while app.panel.model.selected() != index {
        app.panel_key(Key::Down);
    }
    app.panel_key(Key::Enter);
}

pub fn run(app: &mut Controller, output: &Path) -> anyhow::Result<bool> {
    std::fs::create_dir_all(output)?;
    let mut report = Report::default();
    let expected = output.join("expected-position.txt");
    pause(app);

    let rect = app.orb.rect();
    let scale = app.orb.scale();
    if let Ok(saved) = std::fs::read_to_string(&expected) {
        let now = format!("{},{}", rect.x, rect.y);
        report.check(
            "position restored after restart",
            saved == now,
            (&saved, &now),
        );
        std::fs::remove_file(&expected)?;
    }
    let size = (app.settings.diameter as f32 * scale).round() as i32;
    report.check(
        "orb diameter",
        (rect.w, rect.h) == (size, size),
        (rect, scale),
    );
    report.check(
        "default opacity is 80%",
        app.settings.opacity == 0.8,
        app.settings.opacity,
    );
    report.check("orb never activates", app.orb.is_non_activating(), ());
    report.check(
        "starts collapsed, no panel",
        app.state() == OrbState::Collapsed && app.panel.window.is_none(),
        (),
    );
    report.check(
        "search hotkey registered",
        app.hotkey_problem.is_none(),
        &app.hotkey_problem,
    );
    let orb_png = theme(&app.settings);
    render_png(
        &orb_scene(app.settings.diameter as f32, &orb_png),
        (size as u32, size as u32),
        scale,
        &app.graphics.icons,
        &output.join("orb.png"),
    )?;

    let center = rect.center();
    app.orb_press(center);
    app.orb_move(Point::new(center.x + 2, center.y));
    app.orb_release();
    pause(app);
    report.check(
        "click with jitter expands",
        app.state() == OrbState::Expanded && panel_visible(app),
        app.state(),
    );

    let monitors = platform::monitors();
    if let (Some(window), Some(monitor)) = (&app.panel.window, Monitor::nearest(&monitors, center))
    {
        let panel = window.rect();
        report.check(
            "panel inside work area",
            panel == panel.clamp_into(monitor.work),
            (panel, monitor.work),
        );
    }
    for _ in 0..30 {
        pause(app); // icons arrive from the worker, behind the app index
        if app.graphics.pending_count() == 0 {
            break;
        }
    }
    // Icons are lazy: rows scrolled out of view have not been asked for, so only failures count.
    let missing: Vec<&str> = app
        .panel
        .model
        .rows()
        .iter()
        .filter(|r| r.section == "Running")
        .filter(|r| {
            r.item
                .icon
                .as_ref()
                .is_none_or(|s| app.graphics.icons.get(s).is_some_and(|i| i.bgra.is_empty()))
        })
        .map(|r| r.item.title.as_str())
        .collect();
    let settled = app.graphics.pending_count() == 0;
    report.check(
        "running apps have icons",
        missing.is_empty() && settled,
        (&missing, settled),
    );
    let rows = app.panel.model.rows();
    let apps = rows
        .iter()
        .filter(|r| matches!(r.section, "Pinned" | "Running"))
        .count();
    let numbers: Vec<u8> = rows.iter().filter_map(|r| r.number).collect();
    let expected_numbers: Vec<u8> = (1..=9).take(apps).collect();
    report.check(
        "apps are numbered for their shortcuts",
        numbers == expected_numbers,
        &numbers,
    );
    save_panel(app, &output.join("panel.png"))?;
    let status = app.panel.model.status.clone();
    report.check(
        "header has clock, date and keyboard language",
        !status.time.is_empty() && !status.date.is_empty() && !status.language.is_empty(),
        &status,
    );

    app.panel_key(Key::Escape);
    pause(app);
    report.check(
        "escape closes",
        app.state() == OrbState::Collapsed && !panel_visible(app),
        app.state(),
    );

    let before = platform::foreground();
    let hotkey = || platform::Event::Hotkey(1);
    app.handle(hotkey());
    pause(app);
    report.check(
        "shortcut opens the panel",
        app.state() == OrbState::Searching,
        app.state(),
    );
    app.handle(hotkey());
    pause(app);
    report.check(
        "shortcut again hides panel and orb",
        app.state() == OrbState::Collapsed && !app.orb.is_visible() && app.has_tray_icon(),
        app.state(),
    );
    report.check(
        "focus goes back",
        platform::foreground() == before,
        (before, platform::foreground()),
    );
    app.handle(hotkey());
    pause(app);
    report.check(
        "third press brings both back",
        app.orb.is_visible() && panel_visible(app),
        app.state(),
    );

    let language = app.panel.model.status.language.clone();
    if platform::cycle_input_language(true) {
        pause(app);
        let switched = app.panel.model.status.language.clone();
        report.check(
            "language updates while open",
            switched != language,
            (&language, &switched),
        );
        platform::cycle_input_language(false);
        pause(app);
    }

    status_views(app, output, &mut report)?;

    (0..4).for_each(|_| app.panel_key(Key::Tab));
    pause(app);
    let tray: Vec<String> = app
        .panel
        .model
        .rows()
        .iter()
        .map(|r| r.item.title.clone())
        .collect();
    report.check("tab reaches the tray view", !tray.is_empty(), &tray);
    save_panel(app, &output.join("tray.png"))?;
    app.panel_key(Key::Escape);
    app.panel_key(Key::Escape);
    pause(app);

    app.open_search();
    pause(app);
    report.check(
        "hotkey opens search",
        app.state() == OrbState::Searching && panel_visible(app),
        app.state(),
    );
    let focused = app.panel.window.as_ref().is_some_and(|w| w.has_focus());
    report.check("panel has keyboard focus", focused, ());

    "task man".chars().for_each(|c| app.panel_char(c));
    pause(app);
    let titles: Vec<String> = app
        .panel
        .model
        .rows()
        .iter()
        .take(4)
        .map(|r| r.item.title.clone())
        .collect();
    report.check(
        "fuzzy search finds Task Manager",
        titles.iter().any(|t| t.contains("Task Manager")),
        &titles,
    );
    save_panel(app, &output.join("search.png"))?;
    app.panel_key(Key::Escape);
    pause(app);

    app.open_settings();
    pause(app);
    report.check(
        "settings view opens",
        app.panel.model.rows().len() >= orb_settings::FIELDS.len(),
        app.state(),
    );
    // Only read: switching it would change the user's own startup entry.
    let registered = platform::startup(&app.startup_command) == platform::Startup::On;
    let startup = app
        .panel
        .model
        .rows()
        .iter()
        .find(|r| r.item.action == Action::Startup)
        .map(|r| r.control);
    report.check(
        "start with Windows shows what is registered",
        startup == Some(Control::Switch(registered)),
        startup,
    );
    app.panel_key(Key::Right); // first field: diameter
    pause(app);
    let grown = app.orb.rect();
    report.check("diameter setting applies live", grown.w > rect.w, grown);
    app.panel_key(Key::Left);
    pause(app);
    save_panel(app, &output.join("settings.png"))?;
    app.panel_key(Key::Escape); // back to home
    app.panel_key(Key::Escape); // close
    pause(app);
    let rect = app.orb.rect();

    let hotkeys = app.registered_hotkeys();
    app.open_search();
    app.on_game(true);
    pause(app);
    report.check(
        "game hides orb and panel",
        app.state() == OrbState::GamingHidden && !app.orb.is_visible() && !panel_visible(app),
        app.state(),
    );
    report.check(
        "game releases hotkeys",
        app.registered_hotkeys() == 0,
        app.registered_hotkeys(),
    );
    app.open_search();
    app.fire(Trigger::Click);
    report.check(
        "input ignored during game",
        app.state() == OrbState::GamingHidden && !panel_visible(app),
        (),
    );
    app.on_game(false);
    pause(app);
    report.check(
        "game exit restores orb, place and hotkeys",
        app.orb.is_visible() && app.orb.rect() == rect && app.registered_hotkeys() == hotkeys,
        app.orb.rect(),
    );

    app.toggle_orb();
    pause(app);
    report.check(
        "hidden orb leaves a tray icon",
        !app.orb.is_visible() && app.has_tray_icon(),
        (),
    );
    app.handle(platform::Event::TrayActivate);
    report.check(
        "tray click brings the orb back",
        app.orb.is_visible() && !app.has_tray_icon(),
        (),
    );

    // Briefly hides the real taskbar.
    let autohide = platform::taskbar_autohides();
    app.toggle_orb();
    app.settings.hide_taskbar = true;
    app.apply_settings();
    pause(app);
    report.check(
        "hiding the taskbar shows the orb",
        !platform::taskbar_visible() && app.orb.is_visible() && !app.has_tray_icon(),
        (platform::taskbar_visible(), app.orb.is_visible()),
    );
    app.toggle_orb();
    report.check(
        "orb cannot be hidden without a taskbar",
        app.orb.is_visible(),
        (),
    );
    app.settings.hide_taskbar = false;
    app.apply_settings();
    pause(app);
    report.check(
        "taskbar is restored as it was",
        platform::taskbar_visible() && platform::taskbar_autohides() == autohide,
        (platform::taskbar_visible(), autohide),
    );

    // Drag inward from wherever the orb is, so the clamp cannot hide a wrong offset.
    let before = app.orb.rect();
    let start = before.center();
    let monitors = platform::monitors();
    let area = Monitor::nearest(&monitors, start)
        .map(|m| m.work)
        .unwrap_or_default();
    let target = Point::new(
        start.x + if start.x > area.center().x { -200 } else { 200 },
        start.y + if start.y > area.center().y { -100 } else { 100 },
    );
    app.orb_press(start);
    app.orb_move(target);
    report.check(
        "movement past threshold starts a drag",
        app.state() == OrbState::Dragging,
        app.state(),
    );
    app.orb_release();
    pause(app);
    let after = app.orb.rect();
    let followed = (after.x - before.x - (target.x - start.x)).abs() <= 1
        && (after.y - before.y - (target.y - start.y)).abs() <= 1;
    report.check(
        "drag follows the pointer and does not open",
        app.state() == OrbState::Collapsed && !panel_visible(app) && followed,
        (before, after),
    );
    std::fs::write(&expected, format!("{},{}", after.x, after.y))?;

    std::fs::write(output.join("results.txt"), &report.text)?;
    Ok(report.failures == 0)
}
