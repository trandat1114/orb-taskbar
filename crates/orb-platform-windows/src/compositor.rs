//! Direct2D/DirectWrite drawing onto DirectComposition surfaces. Nothing is drawn unless
//! asked: there is no render loop, and transitions run inside the DWM compositor.

use std::collections::HashMap;
use std::path::Path;

use orb_renderer::{Align, Color, Font, Primitive, RectF, Scene, Transition};
use windows::Win32::Foundation::{GENERIC_WRITE, HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_core::{HSTRING, Interface, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::shell::IconImage;
use crate::window::Window;

/// Text formats and device bitmaps for one Direct2D device.
struct Resources {
    dwrite: IDWriteFactory,
    formats: HashMap<(Font, Align), IDWriteTextFormat>,
    bitmaps: HashMap<String, ID2D1Bitmap>,
}

impl Resources {
    fn new() -> anyhow::Result<Self> {
        // SAFETY: standard factory creation.
        let dwrite = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        Ok(Self {
            dwrite,
            formats: HashMap::new(),
            bitmaps: HashMap::new(),
        })
    }

    fn format(&mut self, font: Font, align: Align) -> anyhow::Result<IDWriteTextFormat> {
        if let Some(format) = self.formats.get(&(font, align)) {
            return Ok(format.clone());
        }
        let (family, size, weight) = match font {
            Font::Body => ("Segoe UI Variable Text", 13.0, DWRITE_FONT_WEIGHT_NORMAL),
            Font::Strong => ("Segoe UI Variable Text", 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            Font::Small => ("Segoe UI Variable Text", 11.0, DWRITE_FONT_WEIGHT_NORMAL),
            Font::Input => ("Segoe UI Variable Text", 14.0, DWRITE_FONT_WEIGHT_NORMAL),
            Font::Clock => (
                "Segoe UI Variable Display",
                22.0,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
            ),
            Font::Symbol => ("Segoe Fluent Icons", 14.0, DWRITE_FONT_WEIGHT_NORMAL),
        };
        // SAFETY: strings outlive the calls.
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                &HSTRING::from(family),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format.SetTextAlignment(match align {
                Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let ellipsis = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                ..Default::default()
            };
            format.SetTrimming(&trimming, &ellipsis)?;
            format
        };
        self.formats.insert((font, align), format.clone());
        Ok(format)
    }
}

fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

fn rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

/// Executes a scene. Must be called between `BeginDraw` and `EndDraw`.
fn draw(
    target: &ID2D1RenderTarget,
    resources: &mut Resources,
    scene: &Scene,
    icons: &HashMap<String, IconImage>,
) -> anyhow::Result<()> {
    // SAFETY: every pointer passed below refers to a local that outlives its call, and icon
    // buffers are checked to hold `width * height * 4` bytes by their producer.
    unsafe {
        // Grayscale text: ClearType needs an opaque background.
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = target.CreateSolidColorBrush(&color(Color::rgba(0, 0, 0, 0.0)), None)?;
        for primitive in scene {
            match primitive {
                Primitive::Rect {
                    rect: r,
                    radius,
                    fill,
                    stroke,
                } => {
                    let shape = D2D1_ROUNDED_RECT {
                        rect: rect(*r),
                        radiusX: *radius,
                        radiusY: *radius,
                    };
                    if let Some(fill) = fill {
                        brush.SetColor(&color(*fill));
                        target.FillRoundedRectangle(&shape, &brush);
                    }
                    if let Some((stroke, width)) = stroke {
                        brush.SetColor(&color(*stroke));
                        target.DrawRoundedRectangle(&shape, &brush, *width, None);
                    }
                }
                Primitive::Ellipse {
                    cx,
                    cy,
                    radius,
                    fill,
                    stroke,
                } => {
                    let shape = D2D1_ELLIPSE {
                        point: Vector2 { x: *cx, y: *cy },
                        radiusX: *radius,
                        radiusY: *radius,
                    };
                    if let Some(fill) = fill {
                        brush.SetColor(&color(*fill));
                        target.FillEllipse(&shape, &brush);
                    }
                    if let Some((stroke, width)) = stroke {
                        brush.SetColor(&color(*stroke));
                        target.DrawEllipse(&shape, &brush, *width, None);
                    }
                }
                Primitive::Text {
                    rect: r,
                    text,
                    font,
                    color: c,
                    align,
                } => {
                    let format = resources.format(*font, *align)?;
                    let text: Vec<u16> = text.encode_utf16().collect();
                    brush.SetColor(&color(*c));
                    target.DrawText(
                        &text,
                        &format,
                        &rect(*r),
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                Primitive::Icon {
                    rect: r,
                    source,
                    fallback,
                } => {
                    let Some(image) = icons.get(source).filter(|i| !i.bgra.is_empty()) else {
                        let format = resources.format(Font::Body, Align::Center)?;
                        let text: Vec<u16> = fallback.encode_utf16().collect();
                        brush.SetColor(&color(Color::rgba(0xF2, 0xF4, 0xF8, 1.0)));
                        target.DrawText(
                            &text,
                            &format,
                            &rect(*r),
                            &brush,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                        continue;
                    };
                    if !resources.bitmaps.contains_key(source) {
                        let properties = D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.0,
                            dpiY: 96.0,
                        };
                        let bitmap = target.CreateBitmap(
                            D2D_SIZE_U {
                                width: image.width,
                                height: image.height,
                            },
                            Some(image.bgra.as_ptr().cast()),
                            image.width * 4,
                            &properties,
                        )?;
                        resources.bitmaps.insert(source.clone(), bitmap);
                    }
                    target.DrawBitmap(
                        &resources.bitmaps[source],
                        Some(&rect(*r)),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
                Primitive::PushClip(r) => {
                    target.PushAxisAlignedClip(&rect(*r), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                Primitive::PopClip => target.PopAxisAlignedClip(),
            }
        }
    }
    Ok(())
}

/// The composition tree of one window.
pub struct Surface {
    _target: IDCompositionTarget,
    visual: IDCompositionVisual2,
    content: IDCompositionSurface,
    effect: IDCompositionEffectGroup,
    transform: IDCompositionScaleTransform,
    size: (u32, u32),
}

pub struct Compositor {
    dcomp: IDCompositionDesktopDevice,
    resources: Resources,
}

fn d3d_device(driver: D3D_DRIVER_TYPE) -> windows_core::Result<ID3D11Device> {
    let mut device = None;
    // SAFETY: `device` is a valid out pointer.
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(windows_core::Error::empty)
}

impl Compositor {
    pub fn new() -> anyhow::Result<Self> {
        // WARP rasterises these small, rarely redrawn surfaces on the CPU; DWM still composites them
        // on the GPU. Measured against a hardware device: about 0.7 s faster start and 45 MB less
        // private memory, because no GPU vendor driver is loaded into the process.
        let d3d =
            d3d_device(D3D_DRIVER_TYPE_WARP).or_else(|_| d3d_device(D3D_DRIVER_TYPE_HARDWARE))?;
        // SAFETY: interfaces are valid for the duration of each call.
        unsafe {
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let dcomp: IDCompositionDesktopDevice = DCompositionCreateDevice2(&d2d)?;
            Ok(Self {
                dcomp,
                resources: Resources::new()?,
            })
        }
    }

    /// Releases cached icon bitmaps.
    pub fn trim(&mut self) {
        self.resources.bitmaps.clear();
    }

    pub fn surface(&self, window: &Window, width: u32, height: u32) -> anyhow::Result<Surface> {
        // SAFETY: `window` owns a live HWND.
        unsafe {
            let target = self.dcomp.CreateTargetForHwnd(window.hwnd, true)?;
            let visual = self.dcomp.CreateVisual()?;
            let content = self.dcomp.CreateSurface(
                width.max(1),
                height.max(1),
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            let effect = self.dcomp.CreateEffectGroup()?;
            let transform = self.dcomp.CreateScaleTransform()?;
            visual.SetContent(&content)?;
            visual.SetEffect(&effect)?;
            visual.SetTransform(&transform)?;
            target.SetRoot(&visual)?;
            Ok(Surface {
                _target: target,
                visual,
                content,
                effect,
                transform,
                size: (width, height),
            })
        }
    }

    pub fn render(
        &mut self,
        surface: &mut Surface,
        size: (u32, u32),
        scale: f32,
        scene: &Scene,
        icons: &HashMap<String, IconImage>,
    ) -> anyhow::Result<()> {
        // SAFETY: the context returned by BeginDraw is used only until the matching EndDraw.
        unsafe {
            if surface.size != size {
                surface.content = self.dcomp.CreateSurface(
                    size.0.max(1),
                    size.1.max(1),
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )?;
                surface.visual.SetContent(&surface.content)?;
                surface.size = size;
            }
            let mut offset = POINT::default();
            let context: ID2D1DeviceContext = surface.content.BeginDraw(None, &mut offset)?;
            context.SetDpi(96.0 * scale, 96.0 * scale);
            context.SetTransform(&Matrix3x2::translation(
                offset.x as f32 / scale,
                offset.y as f32 / scale,
            ));
            context.Clear(Some(&color(Color::rgba(0, 0, 0, 0.0))));
            let result = draw(&context, &mut self.resources, scene, icons);
            surface.content.EndDraw()?;
            self.dcomp.Commit()?;
            result
        }
    }

    /// Cubic ease-out from `from` to `to`, evaluated by the compositor.
    fn animation(
        &self,
        from: f32,
        to: f32,
        seconds: f64,
    ) -> anyhow::Result<IDCompositionAnimation> {
        let (delta, d) = (to - from, seconds as f32);
        // SAFETY: plain value arguments.
        unsafe {
            let animation = self.dcomp.CreateAnimation()?;
            animation.AddCubic(
                0.0,
                from,
                3.0 * delta / d,
                -3.0 * delta / (d * d),
                delta / (d * d * d),
            )?;
            animation.End(seconds, to)?;
            Ok(animation)
        }
    }

    /// `origin` is the point (surface pixels) the content grows from.
    pub fn open(
        &self,
        surface: &Surface,
        transition: Option<Transition>,
        origin: (f32, f32),
    ) -> anyhow::Result<()> {
        // SAFETY: interfaces belong to this device.
        unsafe {
            surface.transform.SetCenterX2(origin.0)?;
            surface.transform.SetCenterY2(origin.1)?;
            match transition {
                Some(t) => {
                    surface.effect.SetOpacity(&self.animation(
                        t.from_opacity,
                        1.0,
                        t.seconds,
                    )?)?;
                    if t.from_scale != 1.0 {
                        let grow = self.animation(t.from_scale, 1.0, t.seconds)?;
                        surface.transform.SetScaleX(&grow)?;
                        surface.transform.SetScaleY(&grow)?;
                    }
                }
                None => {
                    surface.effect.SetOpacity2(1.0)?;
                    surface.transform.SetScaleX2(1.0)?;
                    surface.transform.SetScaleY2(1.0)?;
                }
            }
            self.dcomp.Commit()?;
        }
        Ok(())
    }

    /// Subtle press feedback for the orb.
    pub fn press(&self, surface: &Surface, pressed: bool, animated: bool) -> anyhow::Result<()> {
        let center = surface.size.0 as f32 / 2.0;
        let (from, to) = if pressed { (1.0, 0.92) } else { (0.92, 1.0) };
        // SAFETY: interfaces belong to this device.
        unsafe {
            surface.transform.SetCenterX2(center)?;
            surface.transform.SetCenterY2(center)?;
            if animated {
                let animation = self.animation(from, to, 0.1)?;
                surface.transform.SetScaleX(&animation)?;
                surface.transform.SetScaleY(&animation)?;
            } else {
                surface.transform.SetScaleX2(1.0)?;
                surface.transform.SetScaleY2(1.0)?;
            }
            self.dcomp.Commit()?;
        }
        Ok(())
    }
}

/// Renders a scene to a PNG file without touching the screen (self-test and docs).
pub fn render_png(
    scene: &Scene,
    size: (u32, u32),
    scale: f32,
    icons: &HashMap<String, IconImage>,
    path: &Path,
) -> anyhow::Result<()> {
    // SAFETY: COM is initialised on this thread and all objects outlive their use.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmap(
            size.0,
            size.1,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        )?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let properties = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            ..Default::default()
        };
        let target = factory.CreateWicBitmapRenderTarget(&bitmap, &properties)?;
        let mut resources = Resources::new()?;
        target.BeginDraw();
        let drawn = draw(&target, &mut resources, scene, icons);
        target.EndDraw(None, None)?;
        drawn?;

        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows_core::Error::empty)?;
        frame.Initialize(None)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
    }
    Ok(())
}
