//! macOS: a page is a WebKit view (WKWebView) among the window's views. Nothing can be cut out of
//! a view there, so the page goes in a view of its own ([`Frame`]) that shows only the largest
//! part of it that nothing of the app's floats over ([`open_part`]); what floats over the page
//! (the group panel as a layer, a menu, a dialog, a tooltip) shows beside that part, and the rest
//! of the page comes back once it has gone.

use std::borrow::Cow;
use std::fmt::Write as _;

use monun_ui_egui::web_view::open_part;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL};
use wry::{WebView, WebViewExtMacOS as _};

/// Where a view is: the view it is in, which shows the part of the page left clear.
pub struct Frame {
    clip: Option<Retained<NSView>>,
}

impl Frame {
    /// A view just made, moved into a view of its own at the same place.
    pub fn new(webview: &WebView, _taken: &[&Frame]) -> Frame {
        Frame { clip: clip(webview) }
    }

    /// Puts the page at `rect` (the window's physical pixels) and shows the largest part of it
    /// `holes` leave clear; hides it while it is hidden (`None`) or covered all over.
    pub fn place(&self, webview: &WebView, rect: Option<[u32; 4]>, holes: &[[i32; 4]], moved: bool) {
        let Some(clip) = &self.clip else {
            // No view of its own: the page as `wry` places it, whole.
            if moved && let Some(r) = rect {
                let _ = webview.set_bounds(super::bounds(r));
            }
            return;
        };
        let page = webview.webview();
        let window = page.window();
        let (Some([x, y, wide, high]), Some(window)) = (rect, window) else {
            clip.setHidden(true);
            return;
        };
        let (Some(content), Some([left, top, part_w, part_h])) = (window.contentView(), open_part(wide, high, holes)) else {
            clip.setHidden(true);
            return;
        };
        // AppKit's points; up from the bottom unless a view is flipped.
        let scale = Some(window.backingScaleFactor()).filter(|s| *s > 0.0).unwrap_or(1.0);
        let pt = |v: u32| f64::from(v) / scale;
        let (clip_w, clip_h) = (pt(part_w), pt(part_h));
        let clip_top = pt(y.saturating_add(top));
        let clip_y = if content.isFlipped() { clip_top } else { content.bounds().size.height - clip_top - clip_h };
        clip.setFrame(NSRect::new(NSPoint::new(pt(x.saturating_add(left)), clip_y), NSSize::new(clip_w, clip_h)));
        let (page_w, page_h) = (pt(wide), pt(high));
        let page_y = if clip.isFlipped() { -pt(top) } else { clip_h + pt(top) - page_h };
        page.setFrame(NSRect::new(NSPoint::new(-pt(left), page_y), NSSize::new(page_w, page_h)));
        clip.setHidden(false);
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        if let Some(clip) = &self.clip {
            clip.removeFromSuperview();
        }
    }
}

/// The view a page `webview` goes in: in the window's own view, where `wry` put the page, and
/// showing only what is inside it.
fn clip(webview: &WebView) -> Option<Retained<NSView>> {
    let mtm = MainThreadMarker::new()?;
    let page = webview.webview();
    let content = page.window()?.contentView()?;
    let clip = NSView::new(mtm);
    clip.setFrame(page.frame());
    // Before macOS 14 a view never shows what is outside it.
    if objc2::available!(macos = 14.0) {
        clip.setClipsToBounds(true);
    }
    content.addSubview(&clip);
    clip.addSubview(&page);
    Some(clip)
}

/// The address WebKit is given for `url`, or `None` when it can't read it. macOS before 14 takes
/// no character in an address that isn't ASCII, nor one no address holds (a space, a quote…), so
/// those are written as `%XX`; and `wry` would stop the app on an address WebKit can't read, so one
/// is tried first.
pub fn address(url: &str) -> Option<Cow<'_, str>> {
    let bytes = url.as_bytes();
    let hex = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_hexdigit);
    let kept = |i: usize, b: u8| b.is_ascii_alphanumeric() || b"-._~:/?#@!$&'()*+,;=".contains(&b) || (b == b'%' && hex(i + 1) && hex(i + 2));
    let address = if bytes.iter().enumerate().all(|(i, &b)| kept(i, b)) {
        Cow::Borrowed(url)
    } else {
        let mut out = String::with_capacity(url.len() * 3);
        for (i, &b) in bytes.iter().enumerate() {
            if kept(i, b) {
                out.push(char::from(b));
            } else {
                let _ = write!(out, "%{b:02X}");
            }
        }
        Cow::Owned(out)
    };
    NSURL::URLWithString(&NSString::from_str(&address)).map(|_| address)
}
