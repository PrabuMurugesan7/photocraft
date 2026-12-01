// A live brush stroke painted on the GPU (`stroke.rs`): dabs build up a coverage buffer as
// `photocraft_paint`'s stroke buffer does, and the layer's page is the pre-stroke pixels with
// the coverage composited on them. Two modules, split at the composite marker below; `{{FORMAT}}` is
// the page's storage format.

struct Dab {
    // Pixels to update (document coordinates, x0 y0 x1 y1).
    rect: vec4<i32>,
    // The cell's region: x0, y0, width.
    origin: vec4<i32>,
    // Centre x, y, flow, opacity ceiling.
    ca: vec4<f32>,
    // cos, sin, flip x, flip y.
    rot: vec4<f32>,
    // Roundness, core, shoulder, (reach + 0.5)².
    shape: vec4<f32>,
    // Small tip (0 or 1), (reach + 0.75)².
    small: vec4<f32>,
};

@group(0) @binding(0) var<uniform> dab: Dab;
@group(0) @binding(1) var<storage, read_write> cov: array<f32>;

// exp(-u) as (1 - u/64)^64, as `soft_exp` in photocraft_paint.
fn soft_exp(u: f32) -> f32 {
    var g = clamp(1.0 - u / 64.0, 0.0, 1.0);
    for (var i = 0; i < 6; i++) {
        g = g * g;
    }
    return g;
}

fn falloff(d: f32) -> f32 {
    let core = dab.shape.y;
    if d <= core {
        return 1.0;
    }
    let x = (d - core) / dab.shape.z;
    return soft_exp(x * x);
}

// Squared distance in tip space of an offset from the dab centre (y down).
fn tip_d2(dx: f32, dy: f32) -> f32 {
    let ux = dx;
    let uy = -dy;
    let u = (ux * dab.rot.x + uy * dab.rot.y) * dab.rot.z;
    let v = (-ux * dab.rot.y + uy * dab.rot.x) * dab.rot.w;
    let a = u * dab.shape.x;
    return a * a + v * v;
}

@compute @workgroup_size(16, 16)
fn cs_dab(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = dab.rect.x + i32(id.x);
    let y = dab.rect.y + i32(id.y);
    if x >= dab.rect.z || y >= dab.rect.w {
        return;
    }
    let dx = f32(x) + 0.5 - dab.ca.x;
    let dy = f32(y) + 0.5 - dab.ca.y;
    let d2 = tip_d2(dx, dy);
    var val = 0.0;
    if dab.small.x > 0.5 {
        if d2 >= dab.small.y {
            return;
        }
        var offs = array<f32, 4>(-0.375, -0.125, 0.125, 0.375);
        var sum = 0.0;
        for (var j = 0; j < 4; j++) {
            for (var i = 0; i < 4; i++) {
                sum += falloff(sqrt(tip_d2(dx + offs[i], dy + offs[j])));
            }
        }
        val = sum / 16.0;
    } else {
        if d2 >= dab.shape.w {
            return;
        }
        val = falloff(sqrt(d2));
    }
    let v = val * dab.ca.z;
    if v <= 0.0 {
        return;
    }
    let idx = u32(y - dab.origin.y) * u32(dab.origin.z) + u32(x - dab.origin.x);
    let c = cov[idx];
    let ceiling = dab.ca.w;
    if ceiling > c {
        let nv = c + v * (ceiling - c);
        if nv > c {
            cov[idx] = nv;
        }
    }
}

// The composite module (the dab pass binds other resources at the same slots):
//!composite

struct Composite {
    rect: vec4<i32>,
    origin: vec4<i32>,
    // Straight RGBA paint colour.
    color: vec4<f32>,
    // Stroke opacity, erase (0 or 1).
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> comp: Composite;
@group(0) @binding(1) var<storage, read> coverage: array<f32>;
@group(0) @binding(2) var pre: texture_2d<f32>;
@group(0) @binding(3) var out: texture_storage_2d<{{FORMAT}}, write>;

@compute @workgroup_size(16, 16)
fn cs_composite(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = comp.rect.x + i32(id.x);
    let y = comp.rect.y + i32(id.y);
    if x >= comp.rect.z || y >= comp.rect.w {
        return;
    }
    let local = vec2<i32>(x - comp.origin.x, y - comp.origin.y);
    var px = textureLoad(pre, local, 0);
    let c = coverage[u32(local.y) * u32(comp.origin.z) + u32(local.x)];
    let k = min(c * comp.params.x, 1.0);
    if c > 0.0 && k > 0.0 {
        if comp.params.y > 0.5 {
            px.a = px.a * (1.0 - k);
        } else {
            let da = px.a;
            let sa = comp.color.a * k;
            if sa > 0.0 {
                let oa = sa + da * (1.0 - sa);
                if oa > 0.0 {
                    px = vec4<f32>((comp.color.rgb * sa + px.rgb * da * (1.0 - sa)) / oa, oa);
                } else {
                    px.a = oa;
                }
            }
        }
    }
    textureStore(out, local, px);
}
