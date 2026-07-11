struct BlurUniforms {
    blur_direction_x: f32,
    blur_direction_y: f32,
    resolution_x: f32,
    resolution_y: f32,
    blur_amount: f32,

};

@group(1) @binding(0) var u_texture: texture_2d<f32>;
@group(1) @binding(1) var u_sampler: sampler;
// use same group as ShaderParams (ggez uses group 3)
@group(3) @binding(0) var<uniform> u_params: BlurUniforms;

const WEIGHT: array<f32, 5> = array<f32, 5>(
    0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216
);

struct VertexOutput {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@fragment
fn fs_main(v: VertexOutput) -> @location(0) vec4<f32> {
    let uv = v.uv;
    let blur_direction = vec2<f32>(u_params.blur_direction_x, u_params.blur_direction_y);
    let resolution     = vec2<f32>(u_params.resolution_x,     u_params.resolution_y);
    let pixel_size = 1.0 / resolution;

    var result = textureSample(u_texture, u_sampler, uv) * WEIGHT[0];
    let blur_amount = u_params.blur_amount;

    let o1 = blur_direction * 1.0 * pixel_size * blur_amount;
    result += textureSample(u_texture, u_sampler, uv + o1) * WEIGHT[1];
    result += textureSample(u_texture, u_sampler, uv - o1) * WEIGHT[1];

    let o2 = blur_direction * 2.0 * pixel_size * blur_amount;
    result += textureSample(u_texture, u_sampler, uv + o2) * WEIGHT[2];
    result += textureSample(u_texture, u_sampler, uv - o2) * WEIGHT[2];

    let o3 = blur_direction * 3.0 * pixel_size * blur_amount;
    result += textureSample(u_texture, u_sampler, uv + o3) * WEIGHT[3];
    result += textureSample(u_texture, u_sampler, uv - o3) * WEIGHT[3];

    let o4 = blur_direction * 4.0 * pixel_size * blur_amount;
    result += textureSample(u_texture, u_sampler, uv + o4) * WEIGHT[4];
    result += textureSample(u_texture, u_sampler, uv - o4) * WEIGHT[4];


    return result * v.color;
}



// struct BlurUniforms {
//     blur_direction: vec2<f32>,
//     resolution: vec2<f32>,
// };

// @group(1) @binding(0) var u_texture: texture_2d<f32>;
// @group(1) @binding(1) var u_sampler: sampler;
// // REMOVE group(3) for now – no external params
// // @group(3) @binding(0) var<uniform> u_params: BlurUniforms;

// const WEIGHT: array<f32, 5> = array<f32, 5>(
//     0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216
// );

// struct VertexOutput {
//     @builtin(position) pos: vec4<f32>,
//     @location(0) uv: vec2<f32>,
//     @location(1) color: vec4<f32>,
// };

// @fragment
// fn fs_main(v: VertexOutput) -> @location(0) vec4<f32> {
//     let uv = v.uv;

//     // Hard-code for now so we can at least run:
//     let blur_direction = vec2<f32>(1.0, 0.0);
//     let resolution = vec2<f32>(1920.0, 1080.0); // temporary
//     let pixel_size = 1.0 / resolution;

//     var result = textureSample(u_texture, u_sampler, uv) * WEIGHT[0];

//     let o1 = blur_direction * 1.0 * pixel_size;
//     result += textureSample(u_texture, u_sampler, uv + o1) * WEIGHT[1];
//     result += textureSample(u_texture, u_sampler, uv - o1) * WEIGHT[1];

//     let o2 = blur_direction * 2.0 * pixel_size;
//     result += textureSample(u_texture, u_sampler, uv + o2) * WEIGHT[2];
//     result += textureSample(u_texture, u_sampler, uv - o2) * WEIGHT[2];

//     let o3 = blur_direction * 3.0 * pixel_size;
//     result += textureSample(u_texture, u_sampler, uv + o3) * WEIGHT[3];
//     result += textureSample(u_texture, u_sampler, uv - o3) * WEIGHT[3];

//     let o4 = blur_direction * 4.0 * pixel_size;
//     result += textureSample(u_texture, u_sampler, uv + o4) * WEIGHT[4];
//     result += textureSample(u_texture, u_sampler, uv - o4) * WEIGHT[4];

//     return result * v.color;
// }