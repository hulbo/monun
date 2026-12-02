//! A PDF shown inside another view from its bytes alone (an API answer's): no file, no tab. Its
//! pages one under the other, as wide as the room, each drawn by render threads of its own as it
//! comes into view (and the next one ahead), at the screen's pixels.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use egui::{Color32, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use pdfcraft_render::{RenderConfig, RenderPool, RenderRequest};

use super::render::{self, Raster};
use super::{BAR_ROOM, Ready, Why, backdrop, note, page_sizes, why_text};
use crate::page_layout::{self as layout, POINTS_PER_PT};
use crate::theme::Tokens;

/// Each preview's own name for its pages' textures.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A PDF shown from its bytes.
pub struct Preview {
    id: u64,
    bytes: Arc<Vec<u8>>,
    phase: Phase,
    rasters: HashMap<usize, Raster>,
    /// What the render threads were last asked for.
    queue: Vec<RenderRequest>,
}

enum Phase {
    /// Its pages being measured, on a thread.
    Opening(mpsc::Receiver<Result<Vec<[f32; 2]>, Why>>),
    Ready(Box<Ready>),
    Failed(Why),
}

impl Preview {
    /// Starts reading the PDF `bytes`: its pages are measured off the interface's thread.
    pub fn new(bytes: Arc<Vec<u8>>, ctx: &egui::Context) -> Preview {
        let (tx, rx) = mpsc::channel();
        let (read, waker) = (bytes.clone(), ctx.clone());
        let started = std::thread::Builder::new().name("monun-pdf-preview".into()).spawn(move || {
            let sizes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| page_sizes(&read))).unwrap_or(Err(Why::Damaged));
            let _ = tx.send(sizes);
            waker.request_repaint();
        });
        let phase = match started {
            Ok(_) => Phase::Opening(rx),
            Err(e) => Phase::Failed(Why::Read(e.to_string())),
        };
        Preview { id: NEXT.fetch_add(1, Ordering::Relaxed), bytes, phase, rasters: HashMap::new(), queue: Vec::new() }
    }

    /// How many pages it has, once read.
    pub fn pages(&self) -> Option<usize> {
        match &self.phase {
            Phase::Ready(r) => Some(r.sizes.len()),
            _ => None,
        }
    }

    /// Draws it in the rest of `ui`: its pages (a spinner while it is read, or why it can't be).
    pub fn show(&mut self, ui: &mut Ui, lang: crate::i18n::Language) {
        let ctx = ui.ctx().clone();
        let t = Tokens::get(&ctx);
        self.take_sizes();
        let room = ui.available_rect_before_wrap();
        ui.painter().rect_filled(room, 0.0, backdrop(&t));
        let Self { id, phase, rasters, queue, .. } = self;
        let (sizes, pool) = match phase {
            Phase::Ready(r) => (&r.sizes, &r.pool),
            Phase::Opening(_) => {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    ui.spinner();
                });
                return;
            }
            Phase::Failed(why) => {
                note(ui, &why_text(why, lang), &t);
                return;
            }
        };
        for _ in 0..render::PER_FRAME {
            let Some(answer) = pool.try_recv() else { break };
            let page = answer.request.page;
            if answer.error.is_none()
                && let Some(raster) = render::texture(&ctx, format!("monun.pdf.preview.{id}.{page}"), answer)
            {
                rasters.insert(page, raster);
            }
        }
        let (ppp, max_side) = (ctx.pixels_per_point(), ctx.input(|i| i.max_texture_side) as f32);
        let width = (room.width() - BAR_ROOM).max(40.0);
        let scale = layout::fit_scale(sizes, false, width).unwrap_or(POINTS_PER_PT);
        let lay = layout::lay_out(sizes, scale, false, width);
        let scale_dev = scale * ppp;
        let shown = egui::ScrollArea::vertical().id_salt(("monun.pdf_preview", *id)).auto_shrink([false, false]).show_viewport(ui, |ui, view| {
            ui.set_min_size(lay.size);
            let origin = ui.max_rect().min.to_vec2();
            let visible: Vec<usize> = lay.visible(view.top(), view.bottom()).collect();
            for &p in &visible {
                let Some(slot) = lay.pages.get(p).map(|r| r.translate(origin)) else { continue };
                let want = sizes.get(p).map_or(scale_dev, |s| render::raster_scale(*s, scale_dev, max_side));
                paint(ui, rasters.get(&p), slot, (want, ppp), &t);
            }
            visible
        });
        // The pages in view, then the next one, drawn anew at the scale they show at.
        let mut wanted = shown.inner;
        if let Some(next) = wanted.last().map(|p| p + 1).filter(|p| *p < sizes.len()) {
            wanted.push(next);
        }
        let asks: Vec<RenderRequest> = wanted
            .into_iter()
            .filter_map(|p| {
                let want = render::raster_scale(*sizes.get(p)?, scale_dev, max_side);
                let drawn = rasters.get(&p).is_some_and(|r| render::same(r.scale, want));
                (!drawn).then(|| render::pixels(p, want))
            })
            .collect();
        if asks != *queue {
            pool.set_queue(asks.clone());
            *queue = asks;
        }
        if !queue.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
    }

    /// Takes the pages' sizes once the thread measuring them is done, and starts its render threads.
    fn take_sizes(&mut self) {
        let Phase::Opening(rx) = &self.phase else { return };
        self.phase = match rx.try_recv() {
            Ok(Ok(sizes)) => {
                let threads = std::thread::available_parallelism().map_or(2, std::num::NonZero::get).clamp(2, 4) - 1;
                let pool = RenderPool::new(self.bytes.clone(), threads, RenderConfig::default().on_screen());
                Phase::Ready(Box::new(Ready { sizes, pool }))
            }
            Ok(Err(why)) => Phase::Failed(why),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Phase::Failed(Why::Damaged),
        };
    }
}

/// A page in `slot`: white paper, its pixels (on whole pixels once drawn at `want`, stretched
/// until then), a thin edge.
fn paint(ui: &Ui, raster: Option<&Raster>, slot: Rect, (want, ppp): (f32, f32), t: &Tokens) {
    let painter = ui.painter();
    painter.rect_filled(slot.translate(vec2(0.0, 1.5)), 0.0, Color32::from_black_alpha(if t.dark { 90 } else { 30 }));
    painter.rect_filled(slot, 0.0, Color32::WHITE);
    if let Some(r) = raster {
        let rect = if render::same(r.scale, want) {
            let min = pos2((slot.min.x * ppp).round() / ppp, (slot.min.y * ppp).round() / ppp);
            Rect::from_min_size(min, vec2(r.size[0] as f32 / ppp, r.size[1] as f32 / ppp))
        } else {
            slot
        };
        painter.image(r.texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    painter.rect_stroke(slot, 0.0, Stroke::new(1.0, t.ribbon_border), StrokeKind::Outside);
}
