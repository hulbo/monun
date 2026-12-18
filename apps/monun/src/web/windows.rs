//! Windows: a page is a WebView2 view in a window of `wry`'s ([`CONTAINER`]) over the app's, and
//! what the app floats over the page is cut out of that window with a window region.

use std::borrow::Cow;

use winsafe::prelude::*;
use winsafe::{self as w, co};
use wry::WebView;

/// The window class of the window `wry` hosts a view in.
const CONTAINER: &str = "WRY_WEBVIEW";

/// Where a view is: the window it is in.
pub struct Frame {
    container: Option<w::HWND>,
}

impl Frame {
    /// A view just made: its window is the one of the class no other view (`taken`) is in.
    pub fn new(_webview: &WebView, taken: &[&Frame]) -> Frame {
        let container = containers().into_iter().find(|c| !taken.iter().any(|f| f.container.as_ref() == Some(c)));
        Frame { container }
    }

    /// Puts the view at `rect` (when `moved`) and cuts `holes` out of it, or with none shows all of
    /// it; nothing while it is hidden (`None`).
    pub fn place(&self, webview: &WebView, rect: Option<[u32; 4]>, holes: &[[i32; 4]], moved: bool) {
        let Some(r @ [_, _, wide, high]) = rect else { return };
        if moved {
            let _ = webview.set_bounds(super::bounds(r));
        }
        if let Some(container) = &self.container
            && let Err(e) = cut(container, wide, high, holes)
        {
            log::debug!("web page holes: {e}");
        }
    }
}

/// The address WebView2 is given for `url`: as it is.
pub fn address(url: &str) -> Option<Cow<'_, str>> {
    Some(Cow::Borrowed(url))
}

/// The windows views are in (`wry`'s, of class [`CONTAINER`]) in this process's windows.
fn containers() -> Vec<w::HWND> {
    let me = w::GetCurrentProcessId();
    let mut found = Vec::new();
    let _ = w::EnumWindows(|top: w::HWND| {
        if top.GetWindowThreadProcessId().1 == me {
            top.EnumChildWindows(|child: w::HWND| {
                if child.GetClassName().is_ok_and(|class| class == CONTAINER) {
                    found.push(child);
                }
                true
            });
        }
        true
    });
    found
}

/// Cuts `holes` (physical pixels from its top left corner) out of a view's window `wide` × `high`,
/// or with none, shows all of it.
fn cut(container: &w::HWND, wide: u32, high: u32, holes: &[[i32; 4]]) -> w::SysResult<()> {
    if holes.is_empty() {
        return container.SetWindowRgn(&w::HRGN::NULL, true);
    }
    let size = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
    let mut shown = w::HRGN::CreateRectRgn(w::RECT { left: 0, top: 0, right: size(wide), bottom: size(high) })?;
    for &[x, y, hole_w, hole_h] in holes {
        let hole = w::HRGN::CreateRectRgn(w::RECT { left: x, top: y, right: x.saturating_add(hole_w), bottom: y.saturating_add(hole_h) })?;
        shown.CombineRgn(&shown, &hole, co::RGN::DIFF)?;
    }
    container.SetWindowRgn(&shown, true)?;
    // The window owns the region now: it must not be deleted here.
    let _ = shown.leak();
    Ok(())
}
