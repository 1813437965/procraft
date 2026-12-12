// The composited canvas onto the window: a quad placed by the view (move, zoom, rotate).

struct DisplayUniform {
    // the map from the canvas's 0..1 coordinates to clip space: (a, b, c, d) ...
    m0: vec4<f32>,
    // ... (e, f), then 1 when the target encodes sRGB itself, then 1 to show the colours through
    // the look below
    m1: vec4<f32>,
    // the canvas's colours to the target's, in linear light: three rows, c0.w 1 to apply them
    c0: vec4<f32>,
    c1: vec4<f32>,
    c2: vec4<f32>,
    // how far the quad reaches past the canvas's sides (its 0..1 across and down), then 1 to
    // smooth the edge over that; all 0 for a quad drawn exactly
    edge: vec4<f32>,
    // a look the colours go through, in linear light (the display only): rows red, green and
    // blue, each three weights and what is added
    l0: vec4<f32>,
    l1: vec4<f32>,
    l2: vec4<f32>,
    // a target pixel's step in the canvas's 0..1, across (xy) and down (zw), where the edge is
    // smoothed (zoomed far out, where the average's taps go)
    pixel: vec4<f32>,
}

@group(0) @binding(0) var composite: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(1) @binding(0) var<uniform> du: DisplayUniform;

// a colour table taking the canvas's colours to the target's (the display only): red along z,
// green along y, blue along x; c1.w 1 to use it
@group(2) @binding(0) var lut: texture_3d<f32>;
@group(2) @binding(1) var lut_smp: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_display(@builtin(vertex_index) vi: u32) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    // pushed out past each side as far as the edge is smoothed (not at all for a quad drawn exactly)
    let uv = corners[vi % 6u] * (1.0 + 2.0 * du.edge.xy) - du.edge.xy;
    var o: Out;
    o.pos = vec4<f32>(du.m0.x * uv.x + du.m0.z * uv.y + du.m1.x, du.m0.y * uv.x + du.m0.w * uv.y + du.m1.y, 0.0, 1.0);
    o.uv = uv;
    return o;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// How much of the target pixel at `uv` the canvas covers, by how far in from each side its middle
// is (in target pixels): a turned canvas's sides show no steps. The canvas's 0..1 a target pixel
// spans across and down come with the quad (du.edge.xy: the view's map is the same all over it),
// not from the shader's derivatives, and the composite is read at its one level, not by them: on
// a PowerVR B-Series phone's Vulkan the canvas drew nothing at all, where it was the only shader
// that took either, and everything else drew.
fn edge_cover(uv: vec2<f32>) -> f32 {
    if (du.edge.z <= 0.5) {
        return 1.0;
    }
    let inside = min(uv, vec2<f32>(1.0) - uv) / max(du.edge.xy, vec2<f32>(1e-9));
    let covered = clamp(inside + 0.5, vec2<f32>(0.0), vec2<f32>(1.0));
    return covered.x * covered.y;
}

// Which average a display pipeline takes, picked for the view's zoom on the CPU (`Average` in
// canvas.rs: a target pixel spans as many canvas pixels all over the quad): PAIRS by PAIRS taps of
// the exact average (2, 3 or 4; 0 none), the grid with GRID, and both, blended, from 4 to 4.1
// canvas pixels a target pixel. Neither: one tap. Each is a pipeline of its own, holding only the
// taps it takes, each written out with no loop (see `averaged` and `over_grid`): on an Adreno
// 750's Vulkan the same taps read in loops cost three to four times as long.
override PAIRS: u32 = 0u;
override GRID: bool = false;

// The composite as the target pixel at `uv` shows it. Zoomed out (a target pixel spans more than
// a canvas pixel), an average of the canvas pixels about it, of 16 taps at most, so a frame costs
// no more however far out the view or however large the canvas. To 4 canvas pixels a target pixel
// the average is taken exactly by area (`averaged`): a thin line or a fine pattern neither breaks
// up nor shimmers as the view moves, upright or turned. Further out 16 taps can't reach every
// canvas pixel under a target pixel, and a grid of 4 by 4 along the target's pixels takes over
// (`over_grid`), blended in from 4 to 4.1 so that nothing jumps (the blend takes both, 32 taps, so
// it is kept to a sliver of zoom). Else one tap. Which of them is the pipeline's (PAIRS and GRID).
// The spans and steps come with the quad (du.edge.xy and du.pixel, the same all over it) and the
// composite is read at its one level, so nothing takes the shader's derivatives (see
// `edge_cover`).
fn canvas_at(uv: vec2<f32>) -> vec4<f32> {
    // (a quad drawn exactly, as the sharper part is with the canvas's pipeline still set, takes
    // one tap on any of them)
    if ((PAIRS == 0u && !GRID) || du.edge.z <= 0.5) {
        return textureSampleLevel(composite, smp, uv, 0.0);
    }
    if (PAIRS == 0u) {
        return over_grid(uv);
    }
    // the composite's pixels a target pixel spans, across and down
    let size = vec2<f32>(textureDimensions(composite));
    let spans = du.edge.xy * size;
    let near = averaged(uv, size, spans);
    if (!GRID) {
        return near;
    }
    return mix(near, over_grid(uv), clamp((max(spans.x, spans.y) - 4.0) * 10.0, 0.0, 1.0));
}

// The average of 4 by 4 taps over the target pixel's square on the canvas, in rows and columns
// along its sides, each tap written out (as in `averaged`).
fn over_grid(uv: vec2<f32>) -> vec4<f32> {
    var sum = grid_row(vec4<f32>(0.0), uv, -0.375);
    sum = grid_row(sum, uv, -0.125);
    sum = grid_row(sum, uv, 0.125);
    sum = grid_row(sum, uv, 0.375);
    return sum * (1.0 / 16.0);
}

// `sum` and the grid's four taps along the row `down` of the target pixel down from `uv`.
fn grid_row(sum: vec4<f32>, uv: vec2<f32>, down: f32) -> vec4<f32> {
    var row = sum + textureSampleLevel(composite, smp, uv - 0.375 * du.pixel.xy + down * du.pixel.zw, 0.0);
    row += textureSampleLevel(composite, smp, uv - 0.125 * du.pixel.xy + down * du.pixel.zw, 0.0);
    row += textureSampleLevel(composite, smp, uv + 0.125 * du.pixel.xy + down * du.pixel.zw, 0.0);
    row += textureSampleLevel(composite, smp, uv + 0.375 * du.pixel.xy + down * du.pixel.zw, 0.0);
    return row;
}

// The canvas pixels about the target pixel at `uv` (spanning `spans` across and down, to 4.1),
// each weighed by how much of it lies under the target pixel's span widened on each side by half
// of one less than that (`shape_of`): the span alone weighs every canvas pixel alike on an
// upright view, and the widening keeps them within a few hundredths of alike on a turned one
// (whose target pixels' squares lie across the canvas's). The weights change as smoothly as the
// span, and at one canvas pixel a target pixel they are one tap's own. One tap reads two by two
// canvas pixels in their proportion, PAIRS by PAIRS of them: 2 to 2 canvas pixels a target pixel
// (4 taps), 3 to 3 (9), 4 to 4 (16; past 4 the widening narrows to keep within them). The count
// is the pipeline's constant and each tap is written out, with no loop and nothing picked by an
// index, so that a GPU's compiler sees every tap and can read them all at once.
fn averaged(uv: vec2<f32>, size: vec2<f32>, spans: vec2<f32>) -> vec4<f32> {
    let across = shape_of(spans.x);
    let down = shape_of(spans.y);
    // the target pixel's middle, and the first canvas pixel its weights reach from there
    // (composite pixels, each from n to n + 1)
    let middle = uv * size;
    let first = floor(middle - vec2<f32>(across.y, down.y)) - middle;
    let x = pairs_from(first.x, across);
    let y = pairs_from(first.y, down);
    // the weights sum to one: all of them lie between the first column and the last
    var sum = row_of(middle, size, x, y.at.x) * y.weight.x + row_of(middle, size, x, y.at.y) * y.weight.y;
    if (PAIRS >= 3u) {
        sum += row_of(middle, size, x, y.at.z) * y.weight.z;
    }
    if (PAIRS >= 4u) {
        sum += row_of(middle, size, x, y.at.w) * y.weight.w;
    }
    return sum;
}

// Up to four pairs of canvas pixels side by side one way, the first from `first` (canvas pixels
// from the target pixel's middle), weighed as `shape` says (see `shape_of`): where between each
// two's middles one tap reads them in their proportion, and their weight together.
struct Pairs {
    at: vec4<f32>,
    weight: vec4<f32>,
}

fn pairs_from(first: f32, shape: vec4<f32>) -> Pairs {
    // the weight before each pair's second pixel and before its end
    let between = weight_before(first + vec4<f32>(1.0, 3.0, 5.0, 7.0), shape);
    let end = weight_before(first + vec4<f32>(2.0, 4.0, 6.0, 8.0), shape);
    let both = end - vec4<f32>(0.0, end.xyz);
    let at = first + vec4<f32>(0.5, 2.5, 4.5, 6.5) + (end - between) / max(both, vec4<f32>(1e-6));
    return Pairs(at, both);
}

// The taps along a row of pairs at `at` down (canvas pixels from the target pixel's `middle`),
// across as `x` says, each by its weight.
fn row_of(middle: vec2<f32>, size: vec2<f32>, x: Pairs, at: f32) -> vec4<f32> {
    var sum = textureSampleLevel(composite, smp, (vec2<f32>(x.at.x, at) + middle) / size, 0.0) * x.weight.x;
    sum += textureSampleLevel(composite, smp, (vec2<f32>(x.at.y, at) + middle) / size, 0.0) * x.weight.y;
    if (PAIRS >= 3u) {
        sum += textureSampleLevel(composite, smp, (vec2<f32>(x.at.z, at) + middle) / size, 0.0) * x.weight.z;
    }
    if (PAIRS >= 4u) {
        sum += textureSampleLevel(composite, smp, (vec2<f32>(x.at.w, at) + middle) / size, 0.0) * x.weight.w;
    }
    return sum;
}

// The weights' shape for a target pixel spanning `span` canvas pixels one way: as far either side
// of its middle as they stay whole, as they reach at all (then falling straight to nothing), how
// tall they stand, and what the square of how far into a fall is taken by (canvas pixels). Their
// sum across is the span, the widening one less (from 4 what keeps them within 7 in all).
fn shape_of(span: f32) -> vec4<f32> {
    let s = clamp(span, 1.0, 7.0);
    let widen = max(min(s - 1.0, 7.0 - s), 0.0);
    let whole = (s - widen) * 0.5;
    let all = (s + widen) * 0.5;
    let tall = 1.0 / s;
    return vec4<f32>(whole, all, tall, tall / (2.0 * max(widen, 1e-6)));
}

// How much of the weight lies before each of `x` (canvas pixels from the target pixel's middle),
// the weights shaped as `shape` says (see `shape_of`): all of it a canvas pixel's in all. (The
// rise, the flat and the fall each taken as far as `x` reaches into it, with no branch.)
fn weight_before(x: vec4<f32>, shape: vec4<f32>) -> vec4<f32> {
    let whole = vec4<f32>(shape.x);
    let all = vec4<f32>(shape.y);
    let rise = clamp(x, -all, -whole) + all;
    let fall = all - clamp(x, whole, all);
    let flat = clamp(x, -whole, whole) + whole;
    return shape.z * (flat + (all - whole) * 0.5) + shape.w * (rise * rise - fall * fall);
}

@fragment
fn fs_display(i: Out) -> @location(0) vec4<f32> {
    return shown(canvas_at(i.uv)) * edge_cover(i.uv);
}

// The same through a colour table (bound only for a canvas shown through one).
@fragment
fn fs_display_table(i: Out) -> @location(0) vec4<f32> {
    return shown_table(canvas_at(i.uv)) * edge_cover(i.uv);
}

// ---- a line round the canvas, just outside its edge ------------------------------------------
// The quad reaches past each side as far as the line goes (du.edge); the line's colour (sRGB) and
// width in target pixels are in du.l0.

@fragment
fn fs_border(i: Out) -> @location(0) vec4<f32> {
    // how far in from each side this pixel's middle is, in target pixels (negative outside): the
    // quad's reach (du.edge.xy) is the line's width and a pixel more, in the canvas's 0..1
    let pixel = du.edge.xy / (du.l0.w + 1.0);
    let inside = min(i.uv, vec2<f32>(1.0) - i.uv) / max(pixel, vec2<f32>(1e-9));
    // how far out of the canvas it is (its corners square, as two lines crossing)
    let out = max(-inside.x, -inside.y);
    // the share of the pixel in the band from the edge out to the line's width
    let w = du.l0.w;
    let cover = clamp(out + 0.5, 0.0, 1.0) - clamp(out - w + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        discard;
    }
    var rgb = du.l0.rgb;
    if (du.m1.z > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    return vec4<f32>(rgb * cover, cover);
}

// a canvas colour (premultiplied) as the target shows it, without a colour table (see
// `shown_table`)
fn shown(c: vec4<f32>) -> vec4<f32> {
    // see-through parts (a hidden background) show what is drawn behind the canvas, the surround
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return encoded(looked(c.rgb / c.a), c.a);
}

// a canvas colour (premultiplied) as the target shows it, through the bound colour table where
// the uniform says (c1.w 1)
fn shown_table(c: vec4<f32>) -> vec4<f32> {
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    var rgb = looked(c.rgb / c.a);
    if (du.c1.w > 0.5) {
        // between the table's first and last points' centres
        let n = f32(textureDimensions(lut).x);
        let at = clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * ((n - 1.0) / n) + 0.5 / n;
        rgb = textureSampleLevel(lut, lut_smp, at.zyx, 0.0).rgb;
    }
    return encoded(rgb, c.a);
}

// a colour (sRGB, `a` its alpha) premultiplied as the target takes it
fn encoded(c: vec3<f32>, a: f32) -> vec4<f32> {
    var rgb = c;
    if (du.m1.z > 0.5) {
        rgb = srgb_to_linear(rgb);
    }
    return vec4<f32>(rgb * a, a);
}

// a colour (sRGB, not premultiplied) through the look and into the target's colour space, as
// the uniform says
fn looked(c: vec3<f32>) -> vec3<f32> {
    var rgb = c;
    // through the look (perceptual greys, say: each colour as the grey of its luminance, as a
    // soft proof to a grey profile shows it), on linear light, clipped
    if (du.m1.w > 0.5) {
        let lin = srgb_to_linear(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)));
        let through = vec3<f32>(
            dot(du.l0.xyz, lin) + du.l0.w,
            dot(du.l1.xyz, lin) + du.l1.w,
            dot(du.l2.xyz, lin) + du.l2.w,
        );
        rgb = linear_to_srgb(clamp(through, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    // into the target's colour space (another profile's primaries), clipped to it
    if (du.c0.w > 0.5) {
        let lin = srgb_to_linear(rgb);
        let moved = vec3<f32>(dot(du.c0.xyz, lin), dot(du.c1.xyz, lin), dot(du.c2.xyz, lin));
        rgb = linear_to_srgb(clamp(moved, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    return rgb;
}

// ---- a veil: part of the canvas as it was, over it but for a hole ---------------------------
// The texture bound as `composite` is the veil's picture, and du maps its 0..1 to clip space.

struct VeilUniform {
    // the veil's rectangle on the canvas: left, top, width, height (canvas pixels)
    rect: vec4<f32>,
    // the colour round the canvas as the target takes it, for the picture's see-through parts;
    // then how many points the hole's outline has
    surround: vec4<f32>,
    // the hole's outline in canvas pixels, two points an entry
    points: array<vec4<f32>, 32>,
    // how each of the 64 x 64 cells across the rectangle is drawn, two bits a cell row by row
    // (16 a word): 0 wholly in the hole (not drawn), 1 wholly veiled, 2 its pixels tested
    cells: array<vec4<u32>, 64>,
}

@group(3) @binding(0) var<uniform> vu: VeilUniform;

const VEIL_GRID: u32 = 64u;

fn hole_point(k: u32) -> vec2<f32> {
    let e = vu.points[k / 2u];
    return select(e.xy, e.zw, (k & 1u) == 1u);
}

// how cell `i` is drawn
fn veil_cell(i: u32) -> u32 {
    let word = vu.cells[i / 64u][(i / 16u) % 4u];
    return (word >> ((i % 16u) * 2u)) & 3u;
}

struct VeilOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) cell: u32,
}

// one cell of the veil's rectangle an instance (one wholly in the hole drawn as nothing)
@vertex
fn vs_veil(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VeilOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let cell = veil_cell(ii);
    let corner = select(corners[vi % 6u], vec2<f32>(0.0), cell == 0u);
    let uv = (vec2<f32>(f32(ii % VEIL_GRID), f32(ii / VEIL_GRID)) + corner) / f32(VEIL_GRID);
    var o: VeilOut;
    o.pos = vec4<f32>(du.m0.x * uv.x + du.m0.z * uv.y + du.m1.x, du.m0.y * uv.x + du.m0.w * uv.y + du.m1.y, 0.0, 1.0);
    o.uv = uv;
    o.cell = cell;
    return o;
}

@fragment
fn fs_veil(i: VeilOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(composite, smp, i.uv, 0.0);
    let p = vu.rect.xy + i.uv * vu.rect.zw;
    // the canvas pixels a target pixel spans (du.edge.w, as the view's map gives them; not by the
    // shader's derivatives, as the canvas's own): the hole's edge is smoothed over one target pixel
    let across = max(du.edge.w, 1e-4);
    let n = min(u32(vu.surround.w), 64u);
    // how much of this pixel is outside the hole: all of it in a cell wholly veiled, else as
    // far as it is from the hole's edge, which side of it
    var cover = 1.0;
    if (i.cell == 2u && n >= 3u) {
        var inside = false;
        var near = 1e9;
        for (var k = 0u; k < n; k++) {
            let a = hole_point(k);
            let b = hole_point((k + 1u) % n);
            if ((a.y > p.y) != (b.y > p.y)) {
                let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
                if (p.x < x) {
                    inside = !inside;
                }
            }
            let ab = b - a;
            let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
            near = min(near, length(p - a - ab * t));
        }
        cover = clamp(select(near, -near, inside) / across + 0.5, 0.0, 1.0);
    }
    if (cover <= 0.0) {
        return vec4<f32>(0.0);
    }
    let s = shown_table(c);
    // where the picture is see-through, what was round the canvas showed through it
    let rgb = s.rgb + vu.surround.rgb * (1.0 - s.a);
    return vec4<f32>(rgb * cover, cover);
}

// ---- thumbnails: part of a layer box-filtered down to the target ----------------------------
// du.m0 = (target width, target height, source pixels per target pixel in x, in y)
// du.m1 = the part: (left, top, width, height) in 0..1 of the layer

@vertex
fn vs_thumb(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_thumb(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = du.m1.xy + pos.xy / du.m0.xy * du.m1.zw;
    // one to one: the pixel itself
    if (du.m0.z <= 1.0 && du.m0.w <= 1.0) {
        return textureSampleLevel(composite, smp, uv, 0.0);
    }
    // a 4×4 grid of bilinear taps across the source pixels this pixel covers
    let step = du.m1.zw / du.m0.xy / 4.0;
    var sum = vec4<f32>(0.0);
    for (var j = 0; j < 4; j++) {
        for (var i = 0; i < 4; i++) {
            let offset = (vec2<f32>(f32(i), f32(j)) - 1.5) * step;
            sum += textureSampleLevel(composite, smp, uv + offset, 0.0);
        }
    }
    return sum / 16.0;
}

// ---- the brush cursor's outline: a line that shows over any paint ---------------------------
// Each of its pixels takes 1 - v² of the value v shown under it, each channel, v as the screen
// holds it (sRGB-encoded, 0..1): white over black, near-black over white, a light grey over a
// dark one. v is worked out here from the composite as the canvas's own pipeline shows it (du is
// the canvas's uniform: its map, colours, look and table), over the surround outside it, not read
// from the target, so the maths are the same on a target that encodes sRGB itself as on one
// that doesn't. The line is drawn a segment at a time (an instance each: its ends, target
// pixels), each a quad round the segment reaching a pixel past the line's half width; where two
// overlap at a corner, the inside of the line is written the same by both.

struct CursorUniform {
    // target pixels to the canvas's 0..1: (a, b, c, d) ...
    m0: vec4<f32>,
    // ... (e, f), then the line's half width (target pixels)
    m1: vec4<f32>,
    // 2 / the target's width, 2 / its height
    size: vec4<f32>,
    // the colour round the canvas (sRGB)
    surround: vec4<f32>,
}

@group(3) @binding(1) var<uniform> cu: CursorUniform;

struct CursorOut {
    @builtin(position) pos: vec4<f32>,
    // how far along the segment from its start and how far across it (target pixels), then its
    // length
    @location(0) local: vec3<f32>,
    // where it is on the canvas (its 0..1)
    @location(1) uv: vec2<f32>,
}

@vertex
fn vs_cursor(@builtin(vertex_index) vi: u32, @location(0) ends: vec4<f32>) -> CursorOut {
    let d = ends.zw - ends.xy;
    let len = length(d);
    var dir = vec2<f32>(1.0, 0.0);
    if (len > 1e-6) {
        dir = d / len;
    }
    let normal = vec2<f32>(-dir.y, dir.x);
    let reach = cu.m1.z + 1.0;
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    let k = corners[vi % 6u];
    let along = mix(-reach, len + reach, k.x);
    let across = k.y * reach;
    let p = ends.xy + dir * along + normal * across;
    var o: CursorOut;
    o.pos = vec4<f32>(p.x * cu.size.x - 1.0, 1.0 - p.y * cu.size.y, 0.0, 1.0);
    o.local = vec3<f32>(along, across, len);
    o.uv = vec2<f32>(cu.m0.x * p.x + cu.m0.z * p.y + cu.m1.x, cu.m0.y * p.x + cu.m0.w * p.y + cu.m1.y);
    return o;
}

@fragment
fn fs_cursor(i: CursorOut) -> @location(0) vec4<f32> {
    // the share of this pixel the line covers, by how far its middle is from the segment
    let off = vec2<f32>(i.local.x - clamp(i.local.x, 0.0, i.local.z), i.local.y);
    let cover = clamp(cu.m1.z + 0.5 - length(off), 0.0, 1.0);
    if (cover <= 0.0) {
        discard;
    }
    // what the target shows here, as it holds it: the canvas over the surround (its edge smoothed
    // as the canvas's own is; past an edge drawn exactly, the surround alone)
    let surround = encoded(cu.surround.rgb, 1.0);
    let inside = all(i.uv >= vec2<f32>(0.0)) && all(i.uv <= vec2<f32>(1.0));
    var k = edge_cover(i.uv);
    if (du.edge.z <= 0.5 && !inside) {
        k = 0.0;
    }
    let c = shown_table(textureSampleLevel(composite, smp, clamp(i.uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0)) * k;
    var v = clamp(c.rgb + surround.rgb * (1.0 - c.a), vec3<f32>(0.0), vec3<f32>(1.0));
    // as the screen's values
    if (du.m1.z > 0.5) {
        v = linear_to_srgb(v);
    }
    return encoded(vec3<f32>(1.0) - v * v, cover);
}
