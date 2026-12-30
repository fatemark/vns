// Frosted glass panel. Fragment-only so it uses ggez's default vertex stage (like blur.wgsl);
// a previous version defined its own vs_main that bypassed ggez's transform, which is why it
// never rendered. Draw the window-sized backdrop capture at the panel's rect with this shader:
// it samples that capture at the fragment's SCREEN position (not the quad uv), frost-blurs it,
// refracts it near the edges, tints it, and masks the result to a rounded rectangle via an SDF.

// Explicit vec4 groups keep the std140 layout identical to GlassUniforms on the Rust side.
struct GlassUniforms {
    resolution_rect: vec4<f32>, // resolution.xy, rect size.zw
    tint_top: vec4<f32>,
    tint_bottom: vec4<f32>,
    geometry: vec4<f32>,        // corner radius, blur, origin.xy
    optics: vec4<f32>,          // refraction, saturation, grain, sheen
    bevel: vec4<f32>,           // light, dark, compositing opacity, border_width
    border_color: vec4<f32>,    // analytic SDF rim border RGBA
};

@group(1) @binding(0) var u_texture: texture_2d<f32>;
@group(1) @binding(1) var u_sampler: sampler;
// ggez binds ShaderParams uniforms at group 3.
@group(3) @binding(0) var<uniform> glass: GlassUniforms;

struct VertexOutput {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

const TAU: f32 = 6.2831853;

// Signed distance to a rounded box centered at the origin (b = half-size, r = corner radius).
fn sd_round_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

// SDF of this panel, in panel-pixel space centered on the panel middle.
fn sd_panel(p: vec2<f32>) -> f32 {
    let half_size = glass.resolution_rect.zw * 0.5;
    return sd_round_box(p, half_size, glass.geometry.x);
}

// Cheap hash in [0,1); used to jitter the blur ring and add fine frost grain.
fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let resolution = glass.resolution_rect.xy;
    let rect_size = glass.resolution_rect.zw;
    let color1 = glass.tint_top;
    let color2 = glass.tint_bottom;

    let uv = in.uv;                                 // 0..1 across the panel quad
    // The panel renders into its own offscreen target, so in.pos is panel-local; add the panel's
    // window origin to recover the true screen position for sampling the window-sized backdrop.
    let origin = glass.geometry.zw;
    let screen_uv = (in.pos.xy + origin) / resolution; // 0..1 across the window
    let texel = vec2<f32>(1.0, 1.0) / resolution;

    // Panel SDF (pixel space) + outward normal via finite differences.
    let p = (uv - vec2<f32>(0.5, 0.5)) * rect_size;
    let d = sd_panel(p);
    let eps = 1.5;
    let nx = sd_panel(p + vec2<f32>(eps, 0.0)) - sd_panel(p - vec2<f32>(eps, 0.0));
    let ny = sd_panel(p + vec2<f32>(0.0, eps)) - sd_panel(p - vec2<f32>(0.0, eps));
    let normal = normalize(vec2<f32>(nx, ny) + vec2<f32>(0.00001, 0.00001));

    // Refraction: bend the backdrop sample along the edge normal, strongest at the rim, so the
    // panel reads as a thick lens rather than a flat cutout.
    let rim = 1.0 - smoothstep(0.0, 26.0, -d);
    let refracted_uv = screen_uv + normal * rim * glass.optics.x * texel;

    // Clear glass uses a single sample. Frosted glass samples a 32-tap Golden-Angle Vogel spiral
    // with smooth Gaussian weighting so even wide frost radii look silky and free of ring stipple.
    var backdrop = textureSampleLevel(u_texture, u_sampler, refracted_uv, 0.0).rgb;
    if glass.geometry.y > 1.0 {
        let ang0 = hash21(in.pos.xy) * 0.45;
        let radius = glass.geometry.y;
        let golden_angle = 2.39996323;
        var acc = backdrop;
        var wsum = 1.0;
        for (var k = 0; k < 32; k = k + 1) {
            let t = (f32(k) + 0.5) / 32.0;
            let r = sqrt(t) * radius;
            let a = ang0 + f32(k) * golden_angle;
            let offset = vec2<f32>(cos(a), sin(a)) * r * texel;
            let w = exp(-1.65 * t);
            acc = acc + textureSampleLevel(u_texture, u_sampler, refracted_uv + offset, 0.0).rgb * w;
            wsum = wsum + w;
        }
        backdrop = acc / wsum;
    }

    let lum = dot(backdrop, vec3<f32>(0.299, 0.587, 0.114));
    let saturated = mix(vec3<f32>(lum, lum, lum), backdrop, glass.optics.y);

    // Frost tint, brighter at the top.
    let tint = mix(color1, color2, uv.y);
    var col = mix(saturated, tint.rgb, tint.a);

    // Directional bevel: bright rim facing the top-left light, subtle dark rim opposite.
    let light = normalize(vec2<f32>(-0.55, -0.83));
    let ndl = dot(normal, light);
    let rim_band = smoothstep(5.0, 0.0, abs(d));
    col = col + vec3<f32>(max(ndl, 0.0) * rim_band * glass.bevel.x);
    col = col - vec3<f32>(max(-ndl, 0.0) * rim_band * glass.bevel.y);

    // Top sheen + a soft diagonal specular streak + fine grain.
    let sheen = smoothstep(0.55, 0.0, uv.y) * glass.optics.w;
    let streak = smoothstep(0.32, 0.0, abs(uv.x + uv.y - 0.44)) * glass.optics.w * 0.65;
    let grain = (hash21(in.pos.xy + vec2<f32>(7.0, 3.0)) - 0.5) * glass.optics.z;
    col = col + vec3<f32>(sheen + streak + grain);

    // Optional analytic SDF hairline border inside the outer edge (razor-sharp, zero polygon facets).
    let bw = glass.bevel.w;
    if bw > 0.0 && glass.border_color.a > 0.0 {
        let half_bw = bw * 0.5;
        let border_dist = abs(d + half_bw) - half_bw;
        let border_mask = 1.0 - smoothstep(-0.85, 0.85, border_dist);
        let directional_gleam = 0.80 + 0.35 * max(ndl, 0.0);
        let bcol = clamp(glass.border_color.rgb * directional_gleam, vec3<f32>(0.0), vec3<f32>(1.0));
        col = mix(col, bcol, clamp(border_mask * glass.border_color.a, 0.0, 1.0));
    }

    // Rounded-rect mask with anti-aliased edge.
    let aa = 1.15;
    let mask = 1.0 - smoothstep(-aa, aa, d);

    return vec4<f32>(col, mask * in.color.a * glass.bevel.z);
}
