//! Installed applications and icons through the shell namespace. Safe to call from a
//! worker thread that has called [`init_com`].

use orb_core::system::InstalledApp;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Shell::*;
use windows_core::{HSTRING, Interface, PWSTR, w};

/// Single-threaded apartment, as the shell requires. Call once per thread that uses the shell.
pub fn init_com() {
    // SAFETY: no pointers; a second call on the same thread is harmless.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
}

/// Copies and frees a `CoTaskMemAlloc` string returned by the shell.
pub(crate) fn take_string(text: windows_core::Result<PWSTR>) -> Option<String> {
    let text = text.ok()?;
    // SAFETY: on success the shell returns a NUL-terminated string that we own.
    unsafe {
        let owned = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        owned
    }
}

/// Everything in `shell:AppsFolder`: Win32 and Store apps as Start shows them.
pub fn installed_apps() -> anyhow::Result<Vec<InstalledApp>> {
    let mut apps = Vec::new();
    // SAFETY: COM calls on live interfaces; `batch` is a valid out array.
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut batch = [None];
            let mut fetched = 0;
            if items.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = batch[0].take() else { break };
            let name = take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY));
            let id = take_string(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING));
            let (Some(name), Some(id)) = (name, id) else {
                continue;
            };
            let target = item
                .cast::<IShellItem2>()
                .ok()
                .and_then(|i| take_string(i.GetString(&PKEY_Link_TargetParsingPath)));
            apps.push(InstalledApp { id, name, target });
        }
    }
    Ok(apps)
}

/// Premultiplied BGRA, top-down.
#[derive(Clone, Debug, Default)]
pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Decodes an encoded image such as PNG. Requires [`init_com`].
pub fn decode_image(bytes: &[u8]) -> Option<IconImage> {
    // SAFETY: `bytes` outlives the stream reading it; the pixel buffer has the size passed.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 || width > 512 || height > 512 {
            return None;
        }
        let mut bgra = vec![0u8; (width * height * 4) as usize];
        converter
            .CopyPixels(std::ptr::null(), width * 4, &mut bgra)
            .ok()?;
        Some(IconImage {
            width,
            height,
            bgra,
        })
    }
}

/// `source` is a file path or a shell parsing name.
pub fn load_icon(source: &str, pixels: i32) -> Option<IconImage> {
    // SAFETY: the bitmap is owned by us and deleted once; the buffer handed to GetDIBits
    // is exactly `width * height * 4` bytes for the 32-bit format requested.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(source), None).ok()?;
        let bitmap = factory
            .GetImage(
                SIZE {
                    cx: pixels,
                    cy: pixels,
                },
                SIIGBF_ICONONLY,
            )
            .ok()?;
        let mut info = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        let read = GetObjectW(bitmap.into(), size, Some((&raw mut info).cast()));
        let mut image = None;
        if read == size
            && info.bmWidth > 0
            && info.bmHeight > 0
            && info.bmWidth <= 512
            && info.bmHeight <= 512
        {
            let (width, height) = (info.bmWidth as u32, info.bmHeight as u32);
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: info.bmWidth,
                    biHeight: -info.bmHeight,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; (width * height * 4) as usize];
            let screen = GetDC(None);
            let lines = GetDIBits(
                screen,
                bitmap,
                0,
                height,
                Some(bgra.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            if lines != 0 {
                // Some legacy icons come back without an alpha channel.
                if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                    bgra.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|p| p[3] = 255);
                }
                image = Some(IconImage {
                    width,
                    height,
                    bgra,
                });
            }
        }
        let _ = DeleteObject(bitmap.into());
        image
    }
}
