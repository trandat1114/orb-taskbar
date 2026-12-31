//! Input methods. The app shows the word being composed in its own search field, so the
//! system's composition window stays hidden and the text is read here instead.

use std::cell::Cell;

use orb_core::geometry::Rect;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::UI::Input::Ime::*;

use crate::events::{self, Event};

thread_local! {
    static FIELD: Cell<Rect> = const { Cell::new(Rect::new(0, 0, 0, 0)) };
}

/// Where the text field is, in client pixels; candidate lists open next to it.
pub(crate) fn set_field(field: Rect) {
    FIELD.set(field);
}

fn with_context<T>(hwnd: HWND, run: impl FnOnce(HIMC) -> T) -> Option<T> {
    // SAFETY: the context belongs to `hwnd` and is released right after its only use.
    unsafe {
        let context = ImmGetContext(hwnd);
        if context.is_invalid() {
            return None;
        }
        let result = run(context);
        let _ = ImmReleaseContext(hwnd, context);
        Some(result)
    }
}

fn read(context: HIMC, kind: IME_COMPOSITION_STRING) -> String {
    // SAFETY: the first call returns the size in bytes, the second writes at most that many.
    unsafe {
        let size = ImmGetCompositionStringW(context, kind, None, 0);
        if size <= 0 {
            return String::new();
        }
        let mut units = vec![0u16; size as usize / 2];
        let read =
            ImmGetCompositionStringW(context, kind, Some(units.as_mut_ptr().cast()), size as u32);
        units.truncate(read.max(0) as usize / 2);
        String::from_utf16_lossy(&units)
    }
}

pub(crate) fn started(hwnd: HWND) {
    let field = FIELD.get();
    let form = CANDIDATEFORM {
        dwIndex: 0,
        dwStyle: CFS_EXCLUDE,
        ptCurrentPos: POINT {
            x: field.x,
            y: field.y + field.h,
        },
        rcArea: RECT {
            left: field.x,
            top: field.y,
            right: field.x + field.w,
            bottom: field.y + field.h,
        },
    };
    // SAFETY: `form` is fully initialised and only read during the call.
    with_context(hwnd, |context| unsafe {
        let _ = ImmSetCandidateWindow(context, &form);
    });
}

/// One message can both finish a word and start the next, in that order.
pub(crate) fn changed(hwnd: HWND, flags: LPARAM) {
    let has = |kind: IME_COMPOSITION_STRING| flags.0 as u32 & kind.0 != 0;
    with_context(hwnd, |context| {
        if has(GCS_RESULTSTR) {
            events::push(Event::Composed(read(context, GCS_RESULTSTR)));
        }
        if has(GCS_COMPSTR) {
            events::push(Event::Composing(read(context, GCS_COMPSTR)));
        }
    });
    if flags.0 == 0 {
        events::push(Event::Composing(String::new())); // cancelled
    }
}

/// Accepts the unfinished word, so that what follows applies to finished text.
pub(crate) fn finish(hwnd: HWND) {
    // SAFETY: the context is valid for the duration of the closure.
    with_context(hwnd, |context| unsafe {
        let _ = ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_COMPLETE, 0);
    });
}

/// Keeps candidate lists but not the system's own composition window.
pub(crate) fn without_composition_window(lparam: LPARAM) -> LPARAM {
    LPARAM(lparam.0 & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))
}
