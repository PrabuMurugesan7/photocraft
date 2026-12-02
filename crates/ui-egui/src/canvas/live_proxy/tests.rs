use std::sync::Arc;

use serde_json::json;

use super::{LiveProxy, Request, frame};

fn finish(live: &mut LiveProxy) -> (Request, Option<super::Frame>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(done) = live.poll() {
            return done;
        }
        assert!(std::time::Instant::now() < deadline, "the drag preview did not finish");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// A zoomed-out Properties drag makes its frames off the UI thread, one at a time: a setting asked for while one is
/// being made waits for it (nothing queues), the frame carries the dragged setting, and until the drag's first frame
/// lands the canvas keeps the document as it is.
#[test]
fn drag_frames_are_made_one_at_a_time_off_the_ui_thread() {
    let mut s = photocraft_engine::Session::new();
    s.execute("file.new", json!({"width": 64, "height": 48, "background": "#808080"})).unwrap();
    s.execute("layer.newAdjustmentLayer.curves", json!({})).unwrap();
    let st = s.active().unwrap();
    let (doc, layer, revision) = (st.doc.clone(), st.active_layer.unwrap(), st.revision);
    let request = |hash| Request { doc: doc.id, revision, layer, k: 2, hash };
    let lifted = json!({"red": [[0, 0], [128, 230], [255, 255]]});
    let mut live = LiveProxy::default();
    let ctx = egui::Context::default();
    live.start(request(1), ctx.clone(), doc.clone(), None, lifted.clone()).unwrap();
    assert!(live.waiting(doc.id, layer), "no frame of the drag on the canvas yet");
    live.start(request(2), ctx, doc.clone(), None, json!({})).unwrap();
    let (done, made) = finish(&mut live);
    assert_eq!(done, request(1), "the second setting waited for the first frame");
    assert!(live.poll().is_none(), "and was not queued");
    let made = made.expect("a frame");
    live.shown = Some((done, [made.proxy.size.width, made.proxy.size.height]));
    assert!(!live.waiting(doc.id, layer));
    assert!(made.proxy.size.width < doc.size.width, "a reduced copy");
    let unchanged = frame(&doc, Some(made.proxy.clone()), request(3), &json!({})).expect("a frame");
    let mid = made.pixels.px.len() / 2;
    assert!(made.pixels.px[mid][0] > unchanged.pixels.px[mid][0] + 0.1, "the dragged red curve lifts red");
    assert_eq!(made.pixels.px[mid][1], unchanged.pixels.px[mid][1], "and leaves green");
    assert!(Arc::ptr_eq(&unchanged.proxy, &made.proxy), "the next frame reuses the reduced copy");
}
