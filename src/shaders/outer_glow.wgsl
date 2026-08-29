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

// Day gateway hover: warm golden-hour glow. A bright cream rim hugs the artwork's
// silhouette and fades into a wide amber halo, while the artwork itself gets a soft
// sunlit lift so the hover still reads on bright daytime backgrounds. The taps form
// a fixed golden-angle spiral, which keeps the effect cheap enough to re-render
// every frame for the breathing animation.

const TAP_COUNT: i32 = 48;
const GOLDEN_ANGLE: f32 = 2.3999632;

// Halo reach as a fraction of the smaller texture dimension.
// NOTE: all math runs in LINEAR space (sRGB textures/surface), so strengths are much
// smaller than their perceptual effect suggests.
const RADIUS_FRAC: f32 = 0.024;
const CORE_COLOR: vec3f = vec3f(1.0, 0.96, 0.80);
const HALO_COLOR: vec3f = vec3f(1.0, 0.72, 0.30);
const HALO_STRENGTH: f32 = 0.85;
const RIM_STRENGTH: f32 = 0.7;
const INTERIOR_LIFT: f32 = 0.07;
const INNER_RIM_STRENGTH: f32 = 0.20;
const PULSE_SPEED: f32 = 2.1;
const PULSE_AMOUNT: f32 = 0.10;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let base = textureSample(tex, samp, in.uv);

  let tex_dims = vec2<f32>(textureDimensions(tex));
  let pixel_size = 1.0 / tex_dims;
  let pulse = 1.0 + PULSE_AMOUNT * sin(u_glow.time * PULSE_SPEED);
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
  let halo = pow(clamp(cov_wide * 1.4, 0.0, 1.0), 0.6) * HALO_STRENGTH * pulse;
  // Tight warm rim right at the silhouette.
  let rim_light = pow(clamp(cov_tight * 1.8, 0.0, 1.0), 1.5) * RIM_STRENGTH * pulse;

  let glow_alpha = clamp(outside * (halo * 0.7 + rim_light), 0.0, 1.0);
  let glow_rgb = mix(HALO_COLOR, CORE_COLOR, clamp(rim_light / max(RIM_STRENGTH, 0.001), 0.0, 1.0));

  // Inside the artwork: gentle sunlit lift plus edge light on the silhouette,
  // screen-blended so already-bright art doesn't clip to white.
  let inner = pow(clamp(edge_cov * 1.8, 0.0, 1.0), 1.5) * INNER_RIM_STRENGTH * pulse;
  let lift = clamp(INTERIOR_LIFT * pulse + inner, 0.0, 1.0);
  let lifted = 1.0 - (1.0 - base.rgb) * (1.0 - CORE_COLOR * lift);

  let final_rgb = mix(glow_rgb, lifted, base.a);
  let final_a = max(base.a, glow_alpha);
  return vec4<f32>(final_rgb, final_a);
}
