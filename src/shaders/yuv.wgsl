struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

// These bindings MUST match ggez's internal layout
@group(1) @binding(0) var tex:  texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let sample = textureSample(tex, samp, in.uv);

    // Get raw YUV values (already normalized to 0.0-1.0 by Rgba8Unorm)
    let y = sample.r;
    let u = sample.g - 0.5;  // Shift U from [0,1] to [-0.5, 0.5]
    let v = sample.b - 0.5;  // Shift V from [0,1] to [-0.5, 0.5]

    // BT.601 matrix (most common for web video / H.264)
    // Full range YUV to RGB conversion
    let r = y + 1.402 * v;
    let g = y - 0.344136 * u - 0.714136 * v;
    let b = y + 1.772 * u;

    // Clamp to valid range
    let rgb = clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));

    // If your render pipeline expects linear RGB (sRGB texture target):
    let linear_rgb = pow(rgb, vec3<f32>(2.2));

    return vec4<f32>(linear_rgb, 1.0);
}