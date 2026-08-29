struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

// These bindings MUST match ggez's internal layout
@group(1) @binding(0) var tex:  texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

// Ambient wrap for world character sprites: the shader samples the location background in a
// wide blurred disk around each fragment and pulls the sprite's darker tones toward the
// scene's ambient color, plus a gentle exposure nudge toward the scene's brightness. This
// makes a sprite inherit the room's color temperature (warm lamp light, cool night blue)
// without looking translucent — highlights stay untouched.
//
// bg_rect maps sprite UV space into background UV space: bg_uv = bg_rect.xy + uv * bg_rect.zw.
// bg_rect.z is SIGNED so mirrored sprites (negative x scale) map correctly for free.
struct BlendUniforms {
  bg_rect: vec4<f32>,
  // 0 = off, ~0.35 = subtle shadow tinting. NOTE: all math runs in LINEAR space
  // (sRGB textures/surface), so strengths are much smaller than they sound.
  tint_strength: f32,
  // 0 = off, 1 = fully adopt the clamped scene-brightness gain.
  exposure_strength: f32,
};
@group(3) @binding(0) var<uniform> u: BlendUniforms;
@group(3) @binding(1) var bg_tex: texture_2d<f32>;
@group(3) @binding(2) var bg_samp: sampler;

const TAP_COUNT: i32 = 16;
const GOLDEN_ANGLE: f32 = 2.3999632;
// Ambient blur reach as a fraction of the sprite's size in background UV space. Wide on
// purpose: the ambient field must be smooth, or the character reads as see-through.
const AMBIENT_REACH: f32 = 0.4;
// Linear-space mid gray used as the "neutral scene" reference for the exposure gain.
const NEUTRAL_LUM: f32 = 0.18;

fn luminance(rgb: vec3<f32>) -> f32 {
  return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let base = textureSample(tex, samp, in.uv);
  if (base.a < 0.004) {
    return base * in.color;
  }

  // Blurred ambient color of the scene around this fragment (golden-angle disk taps).
  let center = u.bg_rect.xy + in.uv * u.bg_rect.zw;
  let reach = vec2<f32>(abs(u.bg_rect.z), u.bg_rect.w) * AMBIENT_REACH;
  var ambient = vec3<f32>(0.0);
  var weight_sum = 0.0;
  for (var i: i32 = 0; i < TAP_COUNT; i = i + 1) {
    let fi = f32(i) + 0.5;
    let d = sqrt(fi / f32(TAP_COUNT)); // uniform disk distribution, 0..1
    let theta = fi * GOLDEN_ANGLE;
    let uv = center + vec2<f32>(cos(theta), sin(theta)) * d * reach;
    let w = 1.0 - 0.55 * d;
    ambient = ambient + textureSampleLevel(bg_tex, bg_samp, clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * w;
    weight_sum = weight_sum + w;
  }
  ambient = ambient / weight_sum;

  let ambient_lum = max(luminance(ambient), 1e-4);
  // Chromatic direction of the scene light with roughly unit luminance; clamped so heavily
  // saturated backgrounds cannot blow a channel out.
  let ambient_chroma = clamp(ambient / ambient_lum, vec3<f32>(0.0), vec3<f32>(2.2));

  // Shadows absorb the room's light; highlights keep the sprite's own color.
  let lum = luminance(base.rgb);
  let wrap = u.tint_strength * (1.0 - smoothstep(0.05, 0.85, lum));
  var rgb = base.rgb * mix(vec3<f32>(1.0), ambient_chroma, wrap);

  // Exposure adaptation: dim in dark rooms, lift slightly in bright ones. Tightly clamped —
  // this is a nudge, not tone mapping.
  let gain = mix(
    1.0,
    clamp(pow(ambient_lum / NEUTRAL_LUM, 0.35), 0.72, 1.12),
    u.exposure_strength,
  );
  rgb = rgb * gain;

  return vec4<f32>(rgb, base.a) * in.color;
}
