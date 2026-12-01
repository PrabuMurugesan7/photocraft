//! A live stroke painted on the GPU (`Compositor::stroke_dabs`) must show what the CPU commits for
//! the same stroke: both documents are composited by the same compositor, so the comparison sees
//! only the stroke. Skips when no GPU adapter exists.

use photocraft_color::{ColorMode, PixelFormat, SampleType};
use photocraft_doc::{Document, Layer};
use photocraft_geom::{Rect, Size};
use photocraft_gpu::{Compositor, render_to_vec};
use photocraft_paint::{BrushSettings, DabStream, StrokePoint, StrokeRenderer};

use crate::GPU_LOCK;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    comp: Compositor,
    /// The same device with 256 px pages, so a stroke spans many page cells.
    paged: Compositor,
    _lock: std::sync::MutexGuard<'static, ()>,
}

fn gpu() -> Option<Gpu> {
    let lock = GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let adapter = pollster::block_on(crate::instance().request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    if !adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS)
        || Compositor::preferred_acc_format(&adapter) != wgpu::TextureFormat::Rgba32Float
    {
        eprintln!("skipping live stroke tests: no compute shaders or 32-bit float targets");
        return None;
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    let comp = Compositor::try_new_with_format(&device, wgpu::TextureFormat::Rgba32Float).ok()?;
    let mut paged = comp.sibling();
    paged.set_texture_limit(256);
    Some(Gpu { device, queue, comp, paged, _lock: lock })
}

/// A 700 × 420 document: an opaque gradient under the layer the stroke paints, which holds a
/// half-transparent patch (or nothing, for `empty`).
fn document(depth: SampleType, empty: bool) -> Document {
    let (w, h) = (700u32, 420u32);
    let fmt = match depth {
        SampleType::U8 => PixelFormat::RGBA8,
        SampleType::U16 => PixelFormat::RGBA16,
        SampleType::F32 => PixelFormat::RGBA32F,
    };
    let mut d = Document::new("live stroke", Size::new(w, h), ColorMode::Rgb, depth);
    let mut bg = Layer::raster("background", fmt);
    let px: Vec<f32> = (0..w * h).flat_map(|i| [(i % w) as f32 / w as f32, (i / w) as f32 / h as f32, 0.4, 1.0]).collect();
    bg.surface_mut().unwrap().write_region(Rect::new(0, 0, w as i32, h as i32), &px);
    let mut paint = Layer::raster("paint", fmt);
    if !empty {
        paint.surface_mut().unwrap().fill_rect(Rect::new(120, 60, 520, 300), &[0.9, 0.2, 0.1, 0.5]);
    }
    d.layers = vec![bg, paint].into();
    d
}

/// A wavy stroke across the canvas with rising then falling pressure.
fn points() -> Vec<StrokePoint> {
    (0..24)
        .map(|i| {
            let t = i as f64 / 23.0;
            StrokePoint::new(60.0 + t * 580.0, 210.0 + (t * 9.0).sin() * 120.0, (0.25 + (t * std::f64::consts::PI).sin() * 0.75) as f32)
        })
        .collect()
}

fn brush(size: f32, hardness: f32, flow: f32, opacity: f32, erase: bool) -> BrushSettings {
    let mut b = BrushSettings { size, hardness, flow, opacity, erase, color: [0.1, 0.5, 0.95, 1.0], spacing: 0.25, ..Default::default() };
    b.pressure_size = true;
    b.pressure_opacity = true;
    b.smoothing.enabled = false;
    b
}

/// The canvas with the stroke as the CPU commits it, and as the GPU previews it.
fn both(comp: &mut Compositor, device: &wgpu::Device, queue: &wgpu::Queue, doc: &Document, b: &BrushSettings) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
    let canvas = doc.bounds();
    let id = doc.layers[1].id;
    let pts = points();
    // CPU: the renderer the commit uses, fed in the same chunks.
    let pre = doc.layers[1].surface().unwrap().clone();
    let fmt = pre.format();
    let mut renderer = StrokeRenderer::new(b, Some(fmt), 1.0).with_clip(canvas);
    for chunk in pts.chunks(5) {
        renderer.push(chunk);
    }
    let mut committed = doc.clone();
    renderer.composite(&pre, committed.layers[1].surface_mut().unwrap(), None, false, true);
    let cpu = render_to_vec(comp, device, queue, &committed, canvas).unwrap();
    // GPU: the stream's dabs painted into the live stroke, the document before it rendered.
    let mut stream = DabStream::new(b, 1.0, Some(canvas)).expect("a round brush");
    comp.stroke_begin(doc.id, id, stream.style());
    for chunk in pts.chunks(5) {
        let dabs = stream.push(chunk).expect("round dabs");
        comp.stroke_dabs(device, queue, doc, &dabs).unwrap();
    }
    let gpu = render_to_vec(comp, device, queue, doc, canvas).unwrap();
    comp.stroke_end();
    (cpu, gpu)
}

/// Largest channel difference (colour premultiplied, so transparent pixels compare equal).
fn max_diff(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    let pm = |p: &[f32; 4]| [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]];
    a.iter().zip(b).map(|(x, y)| pm(x).iter().zip(pm(y)).map(|(u, v)| (u - v).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}

#[test]
fn the_gpu_preview_shows_what_the_cpu_commits() {
    let Some(mut g) = gpu() else { return };
    let cases = [
        // (depth, empty layer, size, hardness, flow, opacity, erase)
        (SampleType::U8, false, 150.0, 0.0, 1.0, 1.0, false),
        (SampleType::U8, true, 150.0, 1.0, 0.3, 0.8, false),
        (SampleType::U8, false, 90.0, 0.5, 0.6, 1.0, true),
        (SampleType::F32, false, 150.0, 0.0, 0.5, 0.7, false),
        (SampleType::F32, true, 220.0, 0.7, 1.0, 1.0, false),
        (SampleType::U16, false, 120.0, 0.2, 1.0, 1.0, true),
    ];
    for (depth, empty, size, hardness, flow, opacity, erase) in cases {
        let doc = document(depth, empty);
        let b = brush(size, hardness, flow, opacity, erase);
        let before = render_to_vec(&mut g.comp, &g.device, &g.queue, &doc, doc.bounds()).unwrap();
        for paged in [false, true] {
            let comp = if paged { &mut g.paged } else { &mut g.comp };
            let (cpu, gpu) = both(comp, &g.device, &g.queue, &doc, &b);
            let what = format!("{depth:?} empty {empty} size {size} hardness {hardness} flow {flow} opacity {opacity} erase {erase} paged {paged}");
            // 8-bit: the CPU dithers by under half a level and both round; 16- and 32-bit pages
            // hold half floats on the GPU.
            let tol = if depth == SampleType::U8 { 2.5 / 255.0 } else { 3e-3 };
            let diff = max_diff(&cpu, &gpu);
            assert!(diff <= tol, "{what}: preview differs from the commit by {diff}");
            assert!(max_diff(&before, &gpu) > 0.1, "{what}: the preview shows no stroke");
        }
        // The stroke ended: the document renders as it is again.
        let after = render_to_vec(&mut g.comp, &g.device, &g.queue, &doc, doc.bounds()).unwrap();
        assert!(max_diff(&before, &after) == 0.0, "the stroke's textures outlived it");
    }
}

#[test]
fn an_elliptical_rotated_tip_and_tiny_dabs_match_too() {
    let Some(mut g) = gpu() else { return };
    let doc = document(SampleType::F32, true);
    let mut b = brush(60.0, 0.4, 0.8, 1.0, false);
    b.roundness = 0.35;
    b.angle = 30.0;
    // Pressure down to a quarter makes dabs of a few pixels, rasterised by area.
    let (cpu, gpu) = both(&mut g.comp, &g.device, &g.queue, &doc, &b);
    let diff = max_diff(&cpu, &gpu);
    assert!(diff <= 3e-3, "preview differs from the commit by {diff}");
    let mut tiny = brush(5.0, 0.5, 1.0, 1.0, false);
    tiny.spacing = 0.1;
    let (cpu, gpu) = both(&mut g.comp, &g.device, &g.queue, &doc, &tiny);
    let diff = max_diff(&cpu, &gpu);
    assert!(diff <= 3e-3, "small dabs: preview differs from the commit by {diff}");
}
