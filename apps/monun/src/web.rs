//! Web tabs' pages: each the system's web view (through Tauri's `wry`: on Windows WebView2, the
//! Edge engine; on macOS WebKit's) placed in the window where the tab's page goes
//! ([`monun_ui_egui::web_view`]). A view is made the first time its tab is shown, follows the
//! window as it is moved and resized, hides while its tab isn't in front, and closes with its tab.
//! A link that would open a window of its own opens in the same tab.
//!
//! What the app floats over the page (the memo or group panel as a layer, a menu, a dialog, a
//! tooltip) shows over it: on Windows it is cut out of the view, with the page around it
//! ([`windows`]); on macOS the view shows the largest part of the page it leaves clear ([`mac`]).
//! A click on the app's own parts takes the keyboard back from the page.
//!
//! Sign-ins and cookies are kept in `%LOCALAPPDATA%\Monun\WebView2` (on macOS, where WebKit keeps
//! the app's); a test run keeps its own in a folder of its own, removed at its end (on macOS, in
//! memory).
//!
//! The mouse's Back and Forward buttons go through the page's own pages ([`STEPS`]); once there is
//! none left that way, the page passes the button on and the app goes to the file before or after
//! ([`monun_ui_egui::file_history`]).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "windows")]
mod windows;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(target_os = "macos")]
use mac::{Frame, address};
use monun_ui_egui::web_view::{Order, Page, State};
#[cfg(target_os = "windows")]
use windows::{Frame, address};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::raw_window_handle::HasWindowHandle;
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

/// Why a page whose address the web view can't read isn't shown.
const UNREADABLE: &str = "This address can't be opened.";

/// What a page's handlers saw since the last frame: its title, whether it is loading, the
/// addresses it asked to open in a window of their own, and the mouse's Back (`true`) and Forward
/// buttons it passed on.
#[derive(Default)]
struct Seen {
    title: String,
    loading: bool,
    opened: Vec<String>,
    steps: Vec<bool>,
}

/// Run in each page as it loads: the mouse's Back and Forward buttons (3 and 4), on the page or
/// on its tab's tool bar ([`Order::Step`], through `__monunStep`), go back or forward in the
/// page's own pages, and when the page is still where it was a moment later (none left that way),
/// it tells the app by asking to go to [`STEP`]`back` (or `forward`), which the app turns down.
/// (`wry`'s `ipc` drops a message from a `file://` page, whose address `http::Uri` can't read:
/// local HTML files and presentations are such pages.) A page that goes leaves no timer behind.
const STEPS: &str = r#"(() => {
  if (window.__monunStep) return;
  let wait = 0;
  addEventListener('pagehide', () => clearTimeout(wait));
  window.__monunStep = (back) => {
    const at = location.href;
    clearTimeout(wait);
    if (back) history.back(); else history.forward();
    wait = setTimeout(() => {
      if (location.href === at) location.href = 'https://monun.invalid/step/' + (back ? 'back' : 'forward');
    }, 400);
  };
  addEventListener('mouseup', (e) => {
    if (e.button !== 3 && e.button !== 4) return;
    e.preventDefault();
    window.__monunStep(e.button === 3);
  }, true);
})();"#;

/// What the tab's tool bar runs in the page for the mouse's Back (`true`) or Forward button: as
/// [`STEPS`] does on the page, or (a page without it, not loaded yet) straight on to the files.
fn step_script(back: bool) -> String {
    let way = if back { "back" } else { "forward" };
    format!("if (window.__monunStep) window.__monunStep({back}); else location.href = '{STEP}{way}';")
}

/// Where a page asks to go to pass the mouse's Back or Forward button on (`.invalid` is never a
/// real site, should one ever not be turned down).
const STEP: &str = "https://monun.invalid/step/";

/// A page shown: its view, the address it was given, where it is (or hidden), and what it did.
struct View {
    webview: WebView,
    url: String,
    rect: Option<[u32; 4]>,
    seen: Rc<RefCell<Seen>>,
    /// Where the view is in the window, and what floats over it.
    frame: Frame,
    holes: Vec<[i32; 4]>,
}

/// The web views of the window.
pub struct Web {
    context: WebContext,
    views: HashMap<u64, View>,
    /// Pages that couldn't be shown: the address tried and why, so it isn't tried every frame.
    failed: HashMap<u64, (String, String)>,
    /// A test run's data folder, removed at its end.
    temporary: Option<PathBuf>,
    /// A test run with no folder of its own (macOS): its pages keep nothing, in memory.
    private: bool,
}

impl Web {
    /// The web views, keeping their data in `data` (the system's place with none), and a test
    /// run's (`temporary`) only until its end.
    pub fn new(data: Option<PathBuf>, temporary: bool) -> Web {
        Web {
            context: WebContext::new(data.clone()),
            views: HashMap::new(),
            failed: HashMap::new(),
            private: temporary && data.is_none(),
            temporary: data.filter(|_| temporary),
        }
    }

    /// After the app has drawn a frame: the pages it lists are made, placed, shown or hidden, those
    /// of closed tabs close, the user's Back, Forward and Show Again are done, and what each page
    /// did is reported back.
    pub fn sync(&mut self, window: &impl HasWindowHandle, state: &mut State, ctx: &egui::Context) {
        state.host = Some(Ok(()));
        // A click on the app's own parts (the page's clicks never reach it) takes the keyboard back
        // from the page, so the app's keys and fields work again.
        if !self.views.is_empty() && ctx.input(|i| i.pointer.any_pressed()) {
            for view in self.views.values() {
                let _ = view.webview.focus_parent();
            }
        }
        let ids: Vec<u64> = state.panes.iter().map(|p| p.id).collect();
        self.views.retain(|id, _| ids.contains(id));
        self.failed.retain(|id, _| ids.contains(id));
        for pane in &state.panes {
            if let Some(view) = self.views.get_mut(&pane.id) {
                if view.url != pane.url {
                    match address(&pane.url) {
                        Some(url) => {
                            let _ = view.webview.load_url(&url);
                        }
                        None => {
                            self.failed.insert(pane.id, (pane.url.clone(), UNREADABLE.to_string()));
                        }
                    }
                    view.url.clone_from(&pane.url);
                }
                // Placed again when it moves or what floats over it changes (on Windows the region
                // cut out of it is its size).
                let moved = view.rect != pane.rect;
                if moved || view.holes != pane.holes {
                    view.holes.clone_from(&pane.holes);
                    view.frame.place(&view.webview, pane.rect, &pane.holes, moved);
                }
                if moved {
                    if view.rect.is_some() != pane.rect.is_some() {
                        let _ = view.webview.set_visible(pane.rect.is_some());
                    }
                    view.rect = pane.rect;
                }
                continue;
            }
            // Made once it is first shown; one that failed isn't tried again for that address.
            if pane.rect.is_none() || self.failed.get(&pane.id).is_some_and(|(url, _)| *url == pane.url) {
                continue;
            }
            let seen = Rc::new(RefCell::new(Seen::default()));
            let made = address(&pane.url).ok_or_else(|| UNREADABLE.to_string()).and_then(|url| {
                let page = Made { url: &url, rect: pane.rect, private: self.private };
                build(&mut self.context, window, &page, &seen, ctx)
            });
            match made {
                Ok(webview) => {
                    self.failed.remove(&pane.id);
                    let frame = Frame::new(&webview, &self.views.values().map(|v| &v.frame).collect::<Vec<_>>());
                    frame.place(&webview, pane.rect, &pane.holes, false);
                    let holes = pane.holes.clone();
                    self.views.insert(pane.id, View { webview, url: pane.url.clone(), rect: pane.rect, seen, frame, holes });
                }
                Err(why) => {
                    log::warn!("web page {}: {why}", pane.url);
                    self.failed.insert(pane.id, (pane.url.clone(), why));
                }
            }
        }
        // The buttons a page in front passed on, for the files.
        for (id, view) in &self.views {
            let steps = view.seen.try_borrow_mut().map(|mut seen| std::mem::take(&mut seen.steps)).unwrap_or_default();
            if !steps.is_empty() && state.panes.iter().any(|p| p.id == *id && p.rect.is_some()) {
                state.file_steps.extend(steps);
                // Taken in the next frame's logic: one is drawn now, not at the next input.
                ctx.request_repaint();
            }
        }
        for (id, order) in state.orders.drain(..) {
            let Some(view) = self.views.get(&id) else { continue };
            let _ = match order {
                Order::Back => view.webview.evaluate_script("history.back()"),
                Order::Forward => view.webview.evaluate_script("history.forward()"),
                Order::Reload => view.webview.reload(),
                Order::Step { back } => view.webview.evaluate_script(&step_script(back)),
            };
        }
        state.pages.clear();
        for (id, view) in &self.views {
            let (title, loading, opened) = match view.seen.try_borrow_mut() {
                Ok(mut seen) => (seen.title.clone(), seen.loading, std::mem::take(&mut seen.opened)),
                Err(_) => (String::new(), false, Vec::new()),
            };
            // A link to a window of its own opens here, in the tab.
            if let Some(url) = opened.last().and_then(|u| address(u)) {
                let _ = view.webview.load_url(&url);
            }
            // Before its first page has loaded a view is at about:blank: its address is the one given.
            let url = view.webview.url().ok().filter(|u| !u.is_empty() && u != "about:blank").unwrap_or_else(|| view.url.clone());
            state.pages.insert(*id, Page { title, url, loading, error: None });
        }
        for (id, (url, why)) in &self.failed {
            state.pages.insert(*id, Page { url: url.clone(), error: Some(why.clone()), ..Page::default() });
        }
        // A page sent to an address it couldn't read goes; its tab says why.
        self.views.retain(|id, _| !self.failed.contains_key(id));
    }

    /// Closes every page (the app is ending), and a test run's data folder goes.
    pub fn close(&mut self) {
        self.views.clear();
        if let Some(dir) = &self.temporary {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Where a page goes, in the window's physical pixels.
fn bounds([x, y, w, h]: [u32; 4]) -> Rect {
    Rect {
        position: PhysicalPosition::new(i32::try_from(x).unwrap_or(0), i32::try_from(y).unwrap_or(0)).into(),
        size: PhysicalSize::new(w.max(1), h.max(1)).into(),
    }
}

/// A page to make: the address its view is given, where it goes, and whether it keeps nothing.
struct Made<'a> {
    url: &'a str,
    rect: Option<[u32; 4]>,
    private: bool,
}

/// A view of `page` in the window, telling `seen` its title, its loading and the windows it asks
/// for, and the app to draw again when they change.
fn build(
    context: &mut WebContext,
    window: &impl HasWindowHandle,
    page: &Made,
    seen: &Rc<RefCell<Seen>>,
    ctx: &egui::Context,
) -> Result<WebView, String> {
    let (title, load, open, steps) = (Rc::clone(seen), Rc::clone(seen), Rc::clone(seen), Rc::clone(seen));
    let (c1, c2, c3, c4) = (ctx.clone(), ctx.clone(), ctx.clone(), ctx.clone());
    let rect = page.rect;
    WebViewBuilder::new_with_web_context(context)
        .with_url(page.url)
        .with_incognito(page.private)
        .with_initialization_script(STEPS)
        // A page passing the mouse's Back or Forward button on ([`STEPS`]) goes nowhere.
        .with_navigation_handler(move |to| {
            let back = match to.strip_prefix(STEP) {
                Some("back") => true,
                Some("forward") => false,
                Some(_) => return false,
                None => return true,
            };
            if let Ok(mut s) = steps.try_borrow_mut() {
                s.steps.push(back);
            }
            c4.request_repaint();
            false
        })
        .with_bounds(bounds(rect.unwrap_or([0, 0, 1, 1])))
        .with_visible(rect.is_some())
        .with_focused(false)
        .with_document_title_changed_handler(move |t| {
            if let Ok(mut s) = title.try_borrow_mut() {
                s.title = t;
            }
            c1.request_repaint();
        })
        .with_on_page_load_handler(move |event, _| {
            if let Ok(mut s) = load.try_borrow_mut() {
                s.loading = matches!(event, PageLoadEvent::Started);
            }
            c2.request_repaint();
        })
        .with_new_window_req_handler(move |url, _| {
            if let Ok(mut s) = open.try_borrow_mut() {
                s.opened.push(url);
            }
            c3.request_repaint();
            NewWindowResponse::Deny
        })
        .build_as_child(window)
        .map_err(|e| e.to_string())
}
