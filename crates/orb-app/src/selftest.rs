//! `--selftest <dir>` drives the real windows through the application's own handlers
//! without synthesising global input. Run it twice with one `--data-dir` to check that
//! the position survives a restart.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use orb_core::geometry::Point;
use orb_core::input::Key;
use orb_core::state::{OrbState, Trigger};
use orb_core::system::Monitor;
use orb_platform_windows::{self as platform, render_png};
use orb_renderer::orb_scene;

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
        let _ = writeln!(self.text, "{}  {name}  [{detail:?}]", if ok { "PASS" } else { "FAIL" });
    }
}

fn pause(app: &mut Controller) {
    platform::pump(Duration::from_millis(450), |event| {
        // Focus changes made by the user during the test must not close what is being checked.
        matches!(event, platform::Event::PanelDeactivated | platform::Event::Foreground(_)) || app.handle(event)
    });
}

fn panel_visible(app: &Controller) -> bool {
    app.panel.window.as_ref().is_some_and(|w| w.is_visible())
}

fn save_panel(app: &Controller, path: &Path) -> anyhow::Result<()> {
    let scale = app.panel.scale;
    let size = ((orb_ui::WIDTH * scale) as u32, (orb_ui::HEIGHT * scale) as u32);
    render_png(&app.panel.model.scene(&theme(&app.settings)), size, scale, &app.graphics.icons, path)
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
        report.check("position restored after restart", saved == now, (&saved, &now));
        std::fs::remove_file(&expected)?;
    }
    let size = (app.settings.diameter as f32 * scale).round() as i32;
    report.check("orb diameter", (rect.w, rect.h) == (size, size), (rect, scale));
    report.check("default opacity is 80%", app.settings.opacity == 0.8, app.settings.opacity);
    report.check("orb never activates", app.orb.is_non_activating(), ());
    report.check("starts collapsed, no panel", app.state() == OrbState::Collapsed && app.panel.window.is_none(), ());
    report.check("search hotkey registered", app.hotkey_problem.is_none(), &app.hotkey_problem);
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
    report.check("click with jitter expands", app.state() == OrbState::Expanded && panel_visible(app), app.state());

    let monitors = platform::monitors();
    if let (Some(window), Some(monitor)) = (&app.panel.window, Monitor::nearest(&monitors, center)) {
        let panel = window.rect();
        report.check("panel inside work area", panel == panel.clamp_into(monitor.work), (panel, monitor.work));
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
            r.item.icon.as_ref().is_none_or(|s| app.graphics.icons.get(s).is_some_and(|i| i.bgra.is_empty()))
        })
        .map(|r| r.item.title.as_str())
        .collect();
    let settled = app.graphics.pending_count() == 0;
    report.check("running apps have icons", missing.is_empty() && settled, (&missing, settled));
    save_panel(app, &output.join("panel.png"))?;
    let status = app.panel.model.status.clone();
    report.check(
        "header has clock, date and keyboard language",
        !status.time.is_empty() && !status.date.is_empty() && !status.language.is_empty(),
        &status,
    );

    app.panel_key(Key::Escape);
    pause(app);
    report.check("escape closes", app.state() == OrbState::Collapsed && !panel_visible(app), app.state());

    app.open_search();
    pause(app);
    report.check("hotkey opens search", app.state() == OrbState::Searching && panel_visible(app), app.state());
    let focused = app.panel.window.as_ref().is_some_and(|w| w.has_focus());
    report.check("panel has keyboard focus", focused, ());

    "task man".chars().for_each(|c| app.panel_char(c));
    pause(app);
    let titles: Vec<String> = app.panel.model.rows().iter().take(4).map(|r| r.item.title.clone()).collect();
    report.check("fuzzy search finds Task Manager", titles.iter().any(|t| t.contains("Task Manager")), &titles);
    save_panel(app, &output.join("search.png"))?;
    app.panel_key(Key::Escape);
    pause(app);

    app.open_settings();
    pause(app);
    report.check("settings view opens", app.panel.model.rows().len() >= orb_settings::FIELDS.len(), app.state());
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
    report.check("game releases hotkeys", app.registered_hotkeys() == 0, app.registered_hotkeys());
    app.open_search();
    app.fire(Trigger::Click);
    report.check("input ignored during game", app.state() == OrbState::GamingHidden && !panel_visible(app), ());
    app.on_game(false);
    pause(app);
    report.check(
        "game exit restores orb, place and hotkeys",
        app.orb.is_visible() && app.orb.rect() == rect && app.registered_hotkeys() == hotkeys,
        app.orb.rect(),
    );

    // Drag inward from wherever the orb is, so the clamp cannot hide a wrong offset.
    let before = app.orb.rect();
    let start = before.center();
    let monitors = platform::monitors();
    let area = Monitor::nearest(&monitors, start).map(|m| m.work).unwrap_or_default();
    let target = Point::new(
        start.x + if start.x > area.center().x { -200 } else { 200 },
        start.y + if start.y > area.center().y { -100 } else { 100 },
    );
    app.orb_press(start);
    app.orb_move(target);
    report.check("movement past threshold starts a drag", app.state() == OrbState::Dragging, app.state());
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
