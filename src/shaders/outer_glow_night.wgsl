struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

// These bindings MUST match ggez's internal layout
@group(1) @binding(0) var tex:  texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct GlowUniforms {
  time: f32,
};
// use same group as ShaderParams (ggez uses group 3)
@group(3) @binding(0) var<uniform> u_glow: GlowUniforms;

// Night gateway hover: cool moonlit glow. An icy rim hugs the silhouette and bleeds
// into a wider, deeper blue halo than the day shader — night backgrounds are dark, so
// the glow reaches further and the artwork gets a stronger interior lift to separate
// it from the scene. The breathing is slower and layered (two offset sines) so it
// reads as ambient shimmer rather than a blinking highlight.

const TAP_COUNT: i32 = 48;
const GOLDEN_ANGLE: f32 = 2.3999632;

// Halo reach as a fraction of the smaller texture dimension.
// NOTE: all math runs in LINEAR space (sRGB textures/surface), so strengths are much
// smaller than their perceptual effect suggests — dark art amplifies any linear lift.
const RADIUS_FRAC: f32 = 0.030;
const CORE_COLOR: vec3f = vec3f(0.65, 0.85, 1.0);
const HALO_COLOR: vec3f = vec3f(0.18, 0.40, 0.95);
const HALO_STRENGTH: f32 = 0.5;
const RIM_STRENGTH: f32 = 0.45;
const INTERIOR_LIFT: f32 = 0.018;
const INNER_RIM_STRENGTH: f32 = 0.10;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let base = textureSample(tex, samp, in.uv);

  let tex_dims = vec2<f32>(textureDimensions(tex));
  let pixel_size = 1.0 / tex_dims;
  // Slow breathing with a faint faster shimmer layered on top.
  let pulse = 1.0 + 0.12 * sin(u_glow.time * 1.5) + 0.04 * sin(u_glow.time * 3.7 + 1.7);
  let radius_px = min(tex_dims.x, tex_dims.y) * RADIUS_FRAC * (0.95 + 0.05 * pulse);

  // Spiral taps feed three smooth coverage estimates (weighted averages, no max()
  // ring artifacts): a wide kernel for the soft halo, a tight kernel for the rim
  // right at the silhouette, and the tight kernel of inverse alpha for the interior
  // edge light.
  var cov_wide: f32 = 0.0;
  var w_wide: f32 = 0.0;
  var cov_tight: f32 = 0.0;
  var w_tight: f32 = 0.0;
  var edge_cov: f32 = 0.0;
  for (var i: i32 = 0; i < TAP_COUNT; i = i + 1) {
    let fi = f32(i) + 0.5;
    let d = sqrt(fi / f32(TAP_COUNT)); // uniform disk distribution, 0..1
    let theta = fi * GOLDEN_ANGLE;
    let offset = vec2f(cos(theta), sin(theta)) * d * radius_px;
    let a = textureSampleLevel(tex, samp, in.uv + offset * pixel_size, 0.0).a;
    let ww = 1.0 - smoothstep(0.0, 1.0, d);
    let wt = 1.0 - smoothstep(0.0, 0.4, d);
    cov_wide = cov_wide + a * ww;
    w_wide = w_wide + ww;
    cov_tight = cov_tight + a * wt;
    w_tight = w_tight + wt;
    edge_cov = edge_cov + (1.0 - a) * wt;
  }
  cov_wide = cov_wide / w_wide;
  cov_tight = cov_tight / w_tight;
  edge_cov = edge_cov / w_tight;

  let outside = 1.0 - base.a;

  // Wide halo with a gamma lift so it carries further before fading out.
  let halo = pow(clamp(cov_wide * 1.4, 0.0, 1.0), 0.65) * HALO_STRENGTH * pulse;
  // Tight icy rim right at the silhouette.
  let rim_light = pow(clamp(cov_tight * 1.8, 0.0, 1.0), 1.6) * RIM_STRENGTH * pulse;

  let glow_alpha = clamp(outside * (halo * 0.65 + rim_light), 0.0, 1.0);
  let glow_rgb = mix(HALO_COLOR, CORE_COLOR, clamp(rim_light / max(RIM_STRENGTH, 0.001), 0.0, 1.0));

  // Inside the artwork: faint moonlight lift plus edge light on the silhouette,
  // screen-blended so highlights don't clip to white.
  let inner = pow(clamp(edge_cov * 1.8, 0.0, 1.0), 1.6) * INNER_RIM_STRENGTH * pulse;
  let lift = clamp(INTERIOR_LIFT * pulse + inner, 0.0, 1.0);
  let lifted = 1.0 - (1.0 - base.rgb) * (1.0 - CORE_COLOR * lift);

  let final_rgb = mix(glow_rgb, lifted, base.a);
  let final_a = max(base.a, glow_alpha);
  return vec4<f32>(final_rgb, final_a);
}
