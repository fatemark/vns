struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

// These bindings MUST match ggez's internal layout
@group(1) @binding(0) var tex:  texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

const GLOW_STRENGTH: f32 = 1.0;
const GLOW_RADIUS_PX: f32 = 150.0;
const GLOW_COLOR_R: f32 = 0.9;
const GLOW_COLOR_G: f32 = 0.9;
const GLOW_COLOR_B: f32 = 1.0;

const BRIGHTEN_AMOUNT: f32 = 0.05;

fn blendReflect(base: f32, blend: f32) -> f32 {
  return select(min(base * base / (1.0 - blend), 1.0), blend, blend == 1.0);
}

fn blendReflect3(base: vec3f, blend: vec3f) -> vec3f {
  return vec3f(
    blendReflect(base.r, blend.r),
    blendReflect(base.g, blend.g),
    blendReflect(base.b, blend.b)
  );
}

fn blendReflect3Opacity(base: vec3f, blend: vec3f, opacity: f32) -> vec3f {
  return blendReflect3(base, blend) * opacity + base * (1.0 - opacity);
}

fn blendGlow(base: f32, blend: f32) -> f32 {
  return blendReflect(blend, base);
}

fn blendGlow3(base: vec3f, blend: vec3f) -> vec3f {
  return blendReflect3(blend, base);
}

fn blendGlow3Opacity(base: vec3f, blend: vec3f, opacity: f32) -> vec3f {
  return blendGlow3(base, blend) * opacity + base * (1.0 - opacity);
}


@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let base_color = textureSample(tex, samp, in.uv);
  let glow_color = vec3f(GLOW_COLOR_R, GLOW_COLOR_G, GLOW_COLOR_B);

  let brightened_base_rgb = base_color.rgb + BRIGHTEN_AMOUNT;


  let tex_dims = vec2<f32>(textureDimensions(tex));
  let pixel_size = 1.0 / tex_dims;
  let radius_px = min(tex_dims.x, tex_dims.y) * 0.02;

  var max_alpha: f32 = 0.0;
  let radius = i32(radius_px);
  let step_size = max(1, radius / 30); // Sample ~15 steps in each direction

  // Sample in a grid around the current pixel to find the max alpha in the neighborhood
  for (var y: i32 = -radius; y <= radius; y = y + step_size) {
    for (var x: i32 = -radius; x <= radius; x = x + step_size) {
      let offset = vec2<f32>(f32(x), f32(y));
      let dist = length(offset);
      if (dist > radius_px) {
        continue;
      }
      let sample_uv = in.uv + offset * pixel_size;
      let sample_alpha = textureSample(tex, samp, sample_uv).a;
      // Decrease alpha contribution with distance
      let falloff = 1.0 - smoothstep(0.0, radius_px, dist);
      max_alpha = max(max_alpha, sample_alpha * falloff);
    }
  }

  // The glow opacity is the max alpha found, but it should not be applied
  // where the base color is already opaque.
  let glow_opacity = (max_alpha - base_color.a) * GLOW_STRENGTH;

  // Blend the glow color with the base color
  let final_rgb = mix(brightened_base_rgb, glow_color, clamp(glow_opacity, 0.0, 1.0));

  // The final alpha is the max of the base alpha and the glow alpha,
  // so the glow area is not transparent.
  let final_alpha = max(base_color.a, clamp(glow_opacity, 0.0, 1.0));

  return vec4<f32>(final_rgb, final_alpha);
}