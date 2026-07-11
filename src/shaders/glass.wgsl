// Frosted glass panel. Fragment-only so it uses ggez's default vertex stage (like blur.wgsl);
// a previous version defined its own vs_main that bypassed ggez's transform, which is why it
// never rendered. Draw the window-sized backdrop capture at the panel's rect with this shader:
// it samples that capture at the fragment's SCREEN position (not the quad uv), frost-blurs it,
// refracts it near the edges, tints it, and masks the result to a rounded rectangle via an SDF.

// All-f32 uniform block, matching crevice's std140 packing 1:1 (same approach as BlurUniforms).
struct GlassUniforms {
    res_x: f32,
    res_y: f32,
    rect_w: f32,
    rect_h: f32,
    c1r: f32, c1g: f32, c1b: f32, c1a: f32,
    c2r: f32, c2g: f32, c2b: f32, c2a: f32,
    corner_radius: f32,
    blur: f32,
    origin_x: f32,
    origin_y: f32,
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
    let half_size = vec2<f32>(glass.rect_w, glass.rect_h) * 0.5;
    return sd_round_box(p, half_size, glass.corner_radius);
}

// Cheap hash in [0,1); used to jitter the blur ring and add fine frost grain.
fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let resolution = vec2<f32>(glass.res_x, glass.res_y);
    let rect_size = vec2<f32>(glass.rect_w, glass.rect_h);
    let color1 = vec4<f32>(glass.c1r, glass.c1g, glass.c1b, glass.c1a);
    let color2 = vec4<f32>(glass.c2r, glass.c2g, glass.c2b, glass.c2a);

    let uv = in.uv;                                 // 0..1 across the panel quad
    // The panel renders into its own offscreen target, so in.pos is panel-local; add the panel's
    // window origin to recover the true screen position for sampling the window-sized backdrop.
    let origin = vec2<f32>(glass.origin_x, glass.origin_y);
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
    let refracted_uv = screen_uv + normal * rim * 16.0 * texel;

    // Frosted backdrop: 25-tap two-ring rotating disk, jittered per-pixel to avoid banding.
    let ang0 = hash21(in.pos.xy) * TAU;
    let radius = glass.blur;
    var acc = textureSampleLevel(u_texture, u_sampler, refracted_uv, 0.0).rgb;
    var wsum = 1.0;
    for (var k = 0; k < 12; k = k + 1) {
        let a = ang0 + f32(k) * (TAU / 12.0);
        let o1 = vec2<f32>(cos(a), sin(a)) * (radius * 0.55) * texel;
        let o2 = vec2<f32>(cos(a + 0.4), sin(a + 0.4)) * radius * texel;
        acc = acc + textureSampleLevel(u_texture, u_sampler, refracted_uv + o1, 0.0).rgb;
        acc = acc + textureSampleLevel(u_texture, u_sampler, refracted_uv + o2, 0.0).rgb;
        wsum = wsum + 2.0;
    }
    let frost = acc / wsum;

    // Glass concentrates colour slightly: lift saturation of the frosted backdrop.
    let lum = dot(frost, vec3<f32>(0.299, 0.587, 0.114));
    let saturated = mix(vec3<f32>(lum, lum, lum), frost, 1.18);

    // Frost tint, brighter at the top.
    let tint = mix(color1, color2, uv.y);
    var col = mix(saturated, tint.rgb, tint.a);

    // Directional bevel: bright rim facing the top-left light, subtle dark rim opposite.
    let light = normalize(vec2<f32>(-0.55, -0.83));
    let ndl = dot(normal, light);
    let rim_band = smoothstep(6.0, 0.0, abs(d));
    col = col + vec3<f32>(max(ndl, 0.0) * rim_band * 0.55);
    col = col - vec3<f32>(max(-ndl, 0.0) * rim_band * 0.30);

    // Top sheen + a soft diagonal specular streak + fine grain.
    let sheen = smoothstep(0.5, 0.0, uv.y) * 0.06;
    let streak = smoothstep(0.28, 0.0, abs(uv.x + uv.y - 0.42)) * 0.05;
    let grain = (hash21(in.pos.xy + vec2<f32>(7.0, 3.0)) - 0.5) * 0.02;
    col = col + vec3<f32>(sheen + streak + grain);

    // Rounded-rect mask with anti-aliased edge.
    let aa = 1.5;
    let mask = 1.0 - smoothstep(-aa, aa, d);

    return vec4<f32>(col, mask * in.color.a);
}
