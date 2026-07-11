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
const GLOW_COLOR_R: f32 = 1.0;
const GLOW_COLOR_G: f32 = 0.85;
const GLOW_COLOR_B: f32 = 0.5;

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

  // Use the alpha of the texture as the glow opacity
  let glow_opacity = base_color.a * GLOW_STRENGTH;

  let final_rgb = blendGlow3Opacity(base_color.rgb, glow_color, glow_opacity);

  return vec4<f32>(final_rgb, base_color.a);
}