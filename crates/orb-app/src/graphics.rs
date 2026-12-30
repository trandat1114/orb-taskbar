//! Owns the two windows' surfaces and redraws them on demand.

use std::collections::{HashMap, HashSet};

use orb_platform_windows::{Compositor, IconImage, Surface, Window};
use orb_renderer::{Primitive, Scene, Theme, orb_scene};
use orb_settings::Settings;

pub struct Graphics {
    pub compositor: Compositor,
    pub orb: Option<Surface>,
    pub panel: Option<Surface>,
    pub icons: HashMap<String, IconImage>,
    pending: HashSet<String>,
}

pub fn theme(settings: &Settings) -> Theme {
    Theme::new(&settings.background, &settings.accent, settings.opacity)
}

fn draw(
    compositor: &mut Compositor,
    surface: &mut Option<Surface>,
    window: &Window,
    size: (u32, u32),
    scale: f32,
    scene: &Scene,
    icons: &HashMap<String, IconImage>,
) -> anyhow::Result<()> {
    if surface.is_none() {
        *surface = Some(compositor.surface(window, size.0, size.1)?);
    }
    let surface = surface
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("no surface"))?;
    compositor.render(surface, size, scale, scene, icons)
}

impl Graphics {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Self {
            compositor: Compositor::new()?,
            orb: None,
            panel: None,
            icons: HashMap::new(),
            pending: HashSet::new(),
        })
    }

    /// A lost GPU device is rebuilt once; a second failure is only logged.
    fn recover(&mut self) {
        self.orb = None;
        self.panel = None;
        match Compositor::new() {
            Ok(compositor) => self.compositor = compositor,
            Err(error) => tracing::error!(%error, "cannot recreate the graphics device"),
        }
    }

    pub fn draw_orb(&mut self, window: &Window, settings: &Settings) {
        let size = window.rect();
        let scene = orb_scene(settings.diameter as f32, &theme(settings));
        let scale = size.w as f32 / settings.diameter as f32;
        for attempt in 0..2 {
            let drawn = draw(
                &mut self.compositor,
                &mut self.orb,
                window,
                (size.w as u32, size.h as u32),
                scale,
                &scene,
                &self.icons,
            );
            let Err(error) = drawn else { break };
            tracing::warn!(%error, attempt, "orb render failed");
            self.recover();
        }
    }

    /// Returns icon sources the scene needs that have not been requested yet.
    pub fn draw_panel(
        &mut self,
        window: &Window,
        size: (u32, u32),
        scale: f32,
        scene: &Scene,
    ) -> Vec<String> {
        for attempt in 0..2 {
            let drawn = draw(
                &mut self.compositor,
                &mut self.panel,
                window,
                size,
                scale,
                scene,
                &self.icons,
            );
            let Err(error) = drawn else { break };
            tracing::warn!(%error, attempt, "panel render failed");
            self.recover();
        }
        let mut wanted = Vec::new();
        for primitive in scene {
            if let Primitive::Icon { source, .. } = primitive
                && !self.icons.contains_key(source)
                && self.pending.insert(source.clone())
            {
                wanted.push(source.clone());
            }
        }
        wanted
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn store_icon(&mut self, source: String, image: IconImage) {
        if self.icons.len() > 500 {
            self.icons.clear();
            self.compositor.trim();
        }
        self.pending.remove(&source);
        self.icons.insert(source, image);
    }
}
