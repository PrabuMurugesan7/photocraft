//! A live brush stroke the compositor paints itself (`photocraft_gpu`'s `stroke.rs`), for very
//! large round brushes: the canvas refreshes the document as it was before the stroke, and the
//! compositor draws the painted layer from the stroke's own textures, so no layer tile is uploaded
//! while the stroke runs.

use super::{GpuCanvas, Resources, wgpu};

impl GpuCanvas {
    /// Whether this device can paint live strokes (compute shaders: not on WebGL).
    pub fn paints_live_strokes(&self) -> bool {
        self.rs.adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
    }

    /// Start painting a live stroke on `layer` of `doc`. `false` when the compositor isn't ready
    /// (the canvas then shows the CPU's stroke).
    pub fn stroke_begin(&self, doc: photocraft_doc::DocId, layer: photocraft_doc::LayerId, style: photocraft_paint::StrokeStyle) -> bool {
        if self.fault().is_some() || !self.paints_live_strokes() {
            return false;
        }
        let mut r = self.rs.renderer.write();
        let Some(comp) = r.callback_resources.get_mut::<Resources>().and_then(|res| res.compositor.as_mut()) else { return false };
        comp.stroke_begin(doc, layer, style);
        true
    }

    /// Paint `dabs` into the live stroke on `doc` (the document before the stroke); returns the
    /// canvas pixels to refresh.
    pub fn stroke_dabs(&self, doc: &photocraft_doc::Document, dabs: &[photocraft_paint::RoundDab]) -> Result<photocraft_geom::Rect, String> {
        if let Some(f) = self.fault() {
            return Err(f.to_string());
        }
        let (device, queue) = (&self.rs.device, &self.rs.queue);
        let mut r = self.rs.renderer.write();
        let comp = r.callback_resources.get_mut::<Resources>().and_then(|res| res.compositor.as_mut()).ok_or_else(|| "no GPU compositor".to_string())?;
        // A wgpu panic (a device lost mid-stroke) ends the preview, not the app.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| comp.stroke_dabs(device, queue, doc, dabs))) {
            Ok(Ok(r)) => Ok(r),
            Ok(Err(e)) => Err(e.0),
            Err(_) => Err("the GPU stopped painting the stroke".into()),
        }
    }

    /// End the live stroke and free its textures.
    pub fn stroke_end(&self) {
        let mut r = self.rs.renderer.write();
        if let Some(comp) = r.callback_resources.get_mut::<Resources>().and_then(|res| res.compositor.as_mut()) {
            comp.stroke_end();
        }
    }
}
