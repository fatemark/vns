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
const GLOW_COLOR_R: f32 = 0.5;
const GLOW_COLOR_G: f32 = 0.87;
const GLOW_COLOR_B: f32 = 0.9;

const GLOW_SCALE: f32 = 1.2; 
// Pivot for scaling. If your sprite is anchored at the feet, try vec2(0.5, 1.0).
const GLOW_PIVOT: vec2<f32> = vec2<f32>(0.5, 0.5);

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
  // 1. Draw the Glow (Background)
  // Use the standard UVs. Because the quad is drawn larger, this texture sample 
  // will appear stretched/scaled up, acting as the glow.
  let glow_base = textureSample(tex, samp, in.uv);
  let glow_target = vec3f(GLOW_COLOR_R, GLOW_COLOR_G, GLOW_COLOR_B);
  
  // Calculate glow appearance
  // FIX: Use the glow_target color directly, modulated by the texture's alpha.
  // This creates a solid colored silhouette for the glow instead of drawing the sprite texture again.
  let glow_opacity = glow_base.a * GLOW_STRENGTH;
  let glow_rgb = glow_target; 
  
  var final_color = vec4<f32>(glow_rgb, glow_opacity);


  // 2. Draw the Character (Foreground)
  // Calculate UVs to shrink the character back to its original size relative to the pivot.
  let char_uv = (in.uv - GLOW_PIVOT) * GLOW_SCALE + GLOW_PIVOT;

  // Only draw the character if the calculated UVs are valid (inside the texture)
  if (char_uv.x >= 0.0 && char_uv.x <= 1.0 && char_uv.y >= 0.0 && char_uv.y <= 1.0) {
      let char_color = textureSampleLevel(tex, samp, char_uv, 0.0);
      
      // Composite character over glow (Standard Alpha Blending)
      let src_a = char_color.a;
      let dst_a = final_color.a;
      
      let out_a = src_a + dst_a * (1.0 - src_a);
      
      if (out_a > 0.0) {
          let out_rgb = (char_color.rgb * src_a + final_color.rgb * dst_a * (1.0 - src_a)) / out_a;
          final_color = vec4<f32>(out_rgb, out_a);
      }
  }

  return final_color;
}