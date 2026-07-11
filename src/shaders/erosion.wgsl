struct VertexOutput {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

// These bindings MUST match ggez's internal layout
@group(1) @binding(0) var t_diffuse:  texture_2d<f32>;
@group(1) @binding(1) var s_diffuse: sampler;


@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // 1. Get texture dimensions to calculate the size of 1 pixel in UV space
    let dims = vec2<f32>(textureDimensions(t_diffuse));
    let texel_size = vec2<f32>(1.0 / dims.x, 1.0 / dims.y);

    // 2. Sample the current pixel
    let color = textureSample(t_diffuse, s_diffuse, in.uv) * in.color;

    // 3. Check neighbors (Up, Down, Left, Right)
    // We must sample these BEFORE discarding to maintain uniform control flow.
    
    let threshold = 0.9;

    let alpha_up    = textureSample(t_diffuse, s_diffuse, in.uv + vec2<f32>(0.0, -texel_size.y)).a;
    let alpha_down  = textureSample(t_diffuse, s_diffuse, in.uv + vec2<f32>(0.0, texel_size.y)).a;
    let alpha_left  = textureSample(t_diffuse, s_diffuse, in.uv + vec2<f32>(-texel_size.x, 0.0)).a;
    let alpha_right = textureSample(t_diffuse, s_diffuse, in.uv + vec2<f32>(texel_size.x, 0.0)).a;

    // Combine checks: discard if pixel is transparent OR if it's an edge pixel
    if (color.a <= 0.8 || alpha_up < threshold || alpha_down < threshold || alpha_left < threshold || alpha_right < threshold) {
        discard;
    }

    return color;
}