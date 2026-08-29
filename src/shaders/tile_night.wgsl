struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

// These bindings match ggez's built-in textured draw pipeline.
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

fn luminance(rgb: vec3<f32>) -> f32 {
  return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let base = textureSample(tex, samp, in.uv) * in.color;
  if (base.a < 0.004) {
    return base;
  }

  // Work in the linear color supplied by the sRGB texture binding. Pull saturation down before
  // applying a cool exposure shift so colorful daytime terrain still shares one moonlit palette.
  let lum = luminance(base.rgb);
  let desaturated = mix(base.rgb, vec3<f32>(lum), 0.28);
  var night = desaturated * vec3<f32>(0.44, 0.53, 0.72);

  // Blue ambient fill keeps deep shadows readable instead of merely crushing the daytime art.
  let shadow = 1.0 - smoothstep(0.04, 0.55, lum);
  night = night + vec3<f32>(0.006, 0.012, 0.035) * shadow;

  // Retain a little source color in bright materials; this prevents pale roads and roofs from
  // becoming uniformly blue while keeping them clearly darker than their daytime versions.
  let highlight = smoothstep(0.38, 0.9, lum);
  let cool_highlight = base.rgb * vec3<f32>(0.58, 0.64, 0.76);
  night = mix(night, cool_highlight, highlight * 0.30);

  return vec4<f32>(night, base.a);
}
