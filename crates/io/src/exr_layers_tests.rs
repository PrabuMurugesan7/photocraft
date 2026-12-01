use photocraft_codecs::ExrCompression;

use super::{ExrLayer, LayeredExr, encode_layered_exr, part_names};
use crate::exr_parts::{EntryKind, Selection, entries, import};

const W: u32 = 4;
const H: u32 = 2;

/// A canvas-sized layer of one straight-alpha colour.
fn layer(name: &str, rgba: [f32; 4]) -> ExrLayer {
    ExrLayer { name: name.into(), pixels: rgba.repeat((W * H) as usize) }
}

/// Encodes in linear sRGB, so the colours reach the file unconverted.
fn encode(layers: Vec<ExrLayer>, straight: bool, half: bool) -> Vec<u8> {
    let linear = craft_cms::Builtin::LinearSrgb.profile().to_bytes();
    let spec = LayeredExr { width: W, height: H, icc: Some(&linear), layers, half, straight, compression: ExrCompression::Zip16 };
    encode_layered_exr(spec).unwrap().0
}

/// The first pixel of each imported layer, by layer name.
fn first_pixels(bytes: &[u8]) -> Vec<(String, Vec<f32>)> {
    let parts: Vec<String> = entries(bytes).unwrap().into_iter().filter(|e| e.kind == EntryKind::Part).map(|e| e.name).collect();
    let sel = Selection { parts, groups: vec![], view: "both".into(), precomp: false };
    let doc = import("layers", bytes, &sel).unwrap().document;
    assert_eq!((doc.size.width, doc.size.height), (W, H), "every part covers the canvas");
    doc.layers.iter().map(|l| (l.name.clone(), l.surface().unwrap().pixel(0, 0).to_vec())).collect()
}

#[test]
fn each_layer_opens_back_as_its_own_part_with_values_above_one() {
    let bytes = encode(vec![layer("sun", [4.0, 2.5, 1.5, 1.0]), layer("sky", [0.2, 0.3, 0.9, 1.0])], false, false);
    let layers = first_pixels(&bytes);
    let names: Vec<&str> = layers.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["sun", "sky"], "one part per layer, top layer first");
    let sun = &layers[0].1;
    assert!(sun[0] > 3.9 && sun[1] > 2.4, "the highlight keeps its value above 1.0: {sun:?}");
}

#[test]
fn colour_is_premultiplied_unless_straight_is_asked_for() {
    let half_covered = || vec![layer("glow", [0.8, 0.8, 0.8, 0.5])];
    let premultiplied = first_pixels(&encode(half_covered(), false, false))[0].1.clone();
    let straight = first_pixels(&encode(half_covered(), true, false))[0].1.clone();
    assert!(premultiplied[0] < straight[0], "premultiplied colour is darker under partial alpha: {premultiplied:?} vs {straight:?}");
    assert!((premultiplied[0] - straight[0] * straight[3]).abs() < 1e-4, "premultiplied is colour × alpha");
}

#[test]
fn half_floats_keep_highlights() {
    let half = encode(vec![layer("sun", [4.0, 2.5, 1.5, 1.0])], false, true);
    assert!(first_pixels(&half)[0].1[0] > 3.9, "a half float still holds 4.0");
}

#[test]
fn repeated_and_empty_names_get_distinct_part_names() {
    let names = part_names(["fg", "fg", "", "fg 2"]);
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), names.len(), "every part name differs: {names:?}");
    assert!(names.iter().all(|n| !n.trim().is_empty()), "no part is unnamed: {names:?}");
}
