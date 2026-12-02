//! The Properties panel's drag preview of an adjustment layer on a large document, zoomed out: the layer's new
//! settings on a reduced copy of the document, flattened on the CPU ([`super::filter_preview::ensure_proxy_preview`]).
//!
//! On a large layered document a frame takes longer than the pointer takes to move (the reduced copy alone is a
//! composite of every layer), so in the desktop app it is made on a thread of its own: the panel's controls keep
//! following the pointer, the canvas shows the drag's last finished frame, and the next frame starts from the latest
//! settings as soon as one lands. One frame at a time, so a drag never queues the settings it has passed.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use photocraft_doc::{DocId, Document, LayerContent, LayerId};
use serde_json::Value;

/// What a frame shows: the document state it starts from, the dragged layer, the reduction and the settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Request {
    pub doc: DocId,
    pub revision: u64,
    pub layer: LayerId,
    pub k: u32,
    /// The settings (and revision), hashed.
    pub hash: u64,
}

impl Request {
    /// Whether `other` is a frame of the same drag: same document state, layer and reduction, any settings.
    pub fn same_drag(&self, other: &Request) -> bool {
        (self.doc, self.revision, self.layer, self.k) == (other.doc, other.revision, other.layer, other.k)
    }
}

/// A finished frame: the reduced copy it was made from (reused by the next frame) and its flattened pixels.
pub(crate) struct Frame {
    pub proxy: Arc<Document>,
    pub pixels: photocraft_compose::Buffer,
}

/// The frame being made and the one the proxy texture shows.
#[derive(Default)]
pub(crate) struct LiveProxy {
    running: Option<(Request, Receiver<Option<Frame>>)>,
    /// The request the proxy texture shows, and the texture's size.
    pub shown: Option<(Request, [u32; 2])>,
}

impl LiveProxy {
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The proxy texture is gone (its document closed, the GPU canvas was rebuilt).
    pub fn forget(&mut self) {
        self.shown = None;
    }

    /// Whether a drag of `layer` in `doc` has no frame on the canvas yet while its first one is being made: the
    /// canvas then keeps the document as it is rather than compositing every setting at full size meanwhile.
    pub fn waiting(&self, doc: DocId, layer: LayerId) -> bool {
        let of = |r: &Request| r.doc == doc && r.layer == layer;
        self.running.as_ref().is_some_and(|(r, _)| of(r)) && !self.shown.as_ref().is_some_and(|(r, _)| of(r))
    }

    /// Start making `request`'s frame of `doc` with `params` on a thread of its own, from `base` (the reduced copy of
    /// this revision) when there is one. Never while another frame is being made.
    pub fn start(&mut self, request: Request, ctx: egui::Context, doc: Arc<Document>, base: Option<Arc<Document>>, params: Value) -> Result<(), String> {
        if self.busy() {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("adjust-drag-preview".into())
            .spawn(move || {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| frame(&doc, base, request, &params))).ok().flatten();
                let _ = tx.send(made);
                ctx.request_repaint();
            })
            .map_err(|e| format!("Could not start the adjustment preview: {e}"))?;
        self.running = Some((request, rx));
        Ok(())
    }

    /// The frame that finished since the last call, if one did (None in it when it could not be made).
    pub fn poll(&mut self) -> Option<(Request, Option<Frame>)> {
        let made = match self.running.as_ref()?.1.try_recv() {
            Ok(made) => made,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => None,
        };
        let (request, _) = self.running.take()?;
        Some((request, made))
    }
}

/// `request`'s frame: the reduced copy of `doc` (`base`, or made now) with `request.layer`'s adjustment set from
/// `params`, flattened.
pub(crate) fn frame(doc: &Document, base: Option<Arc<Document>>, request: Request, params: &Value) -> Option<Frame> {
    let proxy = base.unwrap_or_else(|| Arc::new(crate::proxy::proxy_document(doc, request.k)));
    let LayerContent::Adjustment(a) = &proxy.layer(request.layer)?.content else { return None };
    let kind = photocraft_engine::commands::adjustment_kind(a);
    let preview = photocraft_engine::adjust_params::from_params(kind, params, Some(a), proxy.mode).unwrap_or_else(|_| a.clone());
    let mut p = (*proxy).clone();
    if let Some(l) = p.layer_mut(request.layer) {
        l.content = LayerContent::Adjustment(preview);
    }
    let pixels = photocraft_compose::flatten(&p);
    Some(Frame { proxy, pixels })
}

#[cfg(test)]
mod tests;
