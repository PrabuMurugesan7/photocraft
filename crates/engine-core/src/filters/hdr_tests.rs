//! 32-bit documents hold scene-linear values: filters that move or relight pixels keep highlights above 1.0 and
//! wide-gamut negatives instead of clipping them to 0..1.

use serde_json::json;

use crate::Session;

const W: i32 = 32;
const H: i32 = 32;

/// A 32-bit layer: mid grey, a 4.0 highlight square in the middle and a small negative (wide-gamut) square.
fn plate() -> Session {
    let mut s = crate::session();
    s.execute("file.new", json!({"width": W, "height": H, "depth": 32})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s.edit("plate", |doc, active| {
        let surf = doc.layer_mut(active.unwrap()).unwrap().surface_mut().unwrap();
        surf.fill_rect(photocraft_geom::Rect::new(0, 0, W, H), &[0.25, 0.25, 0.25, 1.0]);
        surf.fill_rect(photocraft_geom::Rect::new(10, 10, 22, 22), &[4.0, 4.0, 4.0, 1.0]);
        surf.fill_rect(photocraft_geom::Rect::new(2, 2, 6, 6), &[-0.2, -0.2, -0.2, 1.0]);
        Ok(())
    })
    .unwrap();
    s
}

/// The colour samples of the active layer after `id` runs with `params`: (lowest, highest).
fn range_after(id: &str, params: serde_json::Value) -> (f32, f32) {
    let mut s = plate();
    s.execute(id, params).unwrap();
    let st = s.active().unwrap();
    let px = st.doc.layer(st.active_layer.unwrap()).unwrap().surface().unwrap().read_region(photocraft_geom::Rect::new(0, 0, W, H));
    px.as_chunks::<4>().0.iter().flat_map(|p| p[..3].to_vec()).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
}

#[test]
fn warps_keep_the_highlight() {
    let (_, hi) = range_after(crate::distort_cmds::LIQUIFY, json!({"strokes": [{"tool": "forwardWarp", "size": 12, "points": [[16, 16], [20, 16]]}]}));
    assert!(hi > 1.5, "Liquify clipped the 4.0 highlight: max {hi}");
    let (_, hi) = range_after(crate::lens_cmds::WIDE, json!({}));
    assert!(hi > 1.5, "Adaptive Wide Angle clipped the 4.0 highlight: max {hi}");
}

#[test]
fn emboss_and_pointillize_keep_values_above_one() {
    let (lo, hi) = range_after("filter.stylize.emboss", json!({}));
    assert!(hi > 1.0 + 1e-3 && lo >= 0.0, "Emboss relief across the highlight: min {lo}, max {hi}");
    let (_, hi) = range_after("filter.pixelate.pointillize", json!({}));
    assert!(hi > 1.5, "Pointillize clipped the highlight: max {hi}");
}

#[test]
fn solarize_ends_highlights_at_black_and_lighting_keeps_negatives() {
    let (lo, _) = range_after("filter.stylize.solarize", json!({}));
    assert!(lo >= -0.2 - 1e-6, "Solarize pushed the highlight below black: min {lo}");
    let (lo, _) = range_after("filter.render.lightingEffects", json!({}));
    assert!(lo < 0.0, "Lighting Effects clamped the wide-gamut negatives: min {lo}");
}
