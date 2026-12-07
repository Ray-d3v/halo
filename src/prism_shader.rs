use std::sync::OnceLock;

use rune::{ElementShader, ShaderSpec};

/// Prism-lens inspired GPU WGSL fragment shader for the Liquid Glass satellite panel.
/// Ports prism-lens's RoundedRect SDF, dual-Gaussian edge reflection/shadow, and RGB
/// chromatic dispersion rim onto Rune's real-time DirectComposition glass surface.
/// Params:
///   0: corner_radius (logical px)
///   1: is_dark (1.0 dark, 0.0 light)
///   2: rim_strength (0.0..=1.0)
///   3: dispersion_px (chromatic dispersion shift in logical px)
const PANEL_WGSL: &str = r#"
fn gauss(x: f32, mu: f32, sigma: f32) -> f32 {
    let z = (x - mu) / sigma;
    return exp(-0.5 * z * z);
}

fn sdf_rounded_rect(p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let r = min(radius, min(half_size.x, half_size.y));
    let q = abs(p) - (half_size - vec2<f32>(r, r));
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = max(u_rune.size, vec2<f32>(1.0, 1.0));
    let half_s = size * 0.5;
    let local = (in.uv - vec2<f32>(0.5, 0.5)) * size;
    let radius = rune_param(0u);
    let is_dark = rune_param(1u);
    let rim_str = rune_param(2u);
    let disp_px = rune_param(3u);

    let d = sdf_rounded_rect(local, half_s, radius);
    let edge = max(-d, 0.0);

    // Outward radial unit direction near bezel for chromatic dispersion
    let norm_p = local / max(half_s, vec2<f32>(1.0, 1.0));
    let dir_len = max(length(norm_p), 0.001);
    let radial = norm_p / dir_len;

    // Bezel-only fold factor (keeps center text 100% razor sharp)
    let bezel_band = clamp(1.0 - edge / 18.0, 0.0, 1.0);
    let fold = bezel_band * bezel_band;
    let shift_uv = (radial * disp_px * fold) / size;

    let base = rune_sample_srgb(in.uv);
    let r_ch = rune_sample_srgb(clamp(in.uv - shift_uv, vec2<f32>(0.0), vec2<f32>(1.0))).r;
    let g_ch = base.g;
    let b_ch = rune_sample_srgb(clamp(in.uv + shift_uv, vec2<f32>(0.0), vec2<f32>(1.0))).b;
    var rgb = vec3<f32>(r_ch, g_ch, b_ch);

    // Directional optical lighting (stronger specular sheen on top-left rim)
    let dir_light = clamp(0.62 - 0.38 * norm_p.y - 0.16 * norm_p.x, 0.25, 1.15);

    // prism-lens calibrated dual-Gaussian edge shade & shine
    let shade = (gauss(edge, 1.2, 0.85) * 0.24 + gauss(edge, 5.0, 1.1) * 0.08) * rim_str;
    let shine_r = (gauss(edge, 2.2, 0.95) * 0.26 + gauss(edge, 6.5, 1.3) * 0.06) * rim_str;
    let shine_g = (gauss(edge, 2.8, 0.95) * 0.28 + gauss(edge, 7.2, 1.3) * 0.07) * rim_str;
    let shine_b = (gauss(edge, 3.5, 1.00) * 0.34 + gauss(edge, 8.0, 1.4) * 0.09) * rim_str;

    // Subtle prismatic chromatic sheen along the glass rim (cyan-blue-violet dispersion)
    let prism_spec = vec3<f32>(shine_r, shine_g, shine_b) * dir_light * mix(0.65, 1.0, is_dark);

    // Subtle internal caustic tint near top edge
    let top_caustic = gauss(in.uv.y * size.y, 10.0, 14.0) * 0.045 * mix(0.4, 1.0, is_dark);
    rgb = rgb * (1.0 - shade * mix(0.55, 1.0, is_dark)) + prism_spec + vec3<f32>(0.45, 0.72, 1.0) * top_caustic;

    let out_a = base.a;
    return rune_from_srgb(vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), out_a));
}
"#;

/// Prism-lens inspired GPU WGSL fragment shader for the 6-sector radial ring.
/// Adds radial chromatic dispersion on sector rims and dual-Gaussian glass specular highlights.
/// Params:
///   0: is_dark (1.0 dark, 0.0 light)
///   1: active_angle (radians, screen y-down)
///   2: dispersion_px (chromatic shift in logical px)
const RING_WGSL: &str = r#"
fn gauss(x: f32, mu: f32, sigma: f32) -> f32 {
    let z = (x - mu) / sigma;
    return exp(-0.5 * z * z);
}

@fragment
fn fs_main(in: RuneShaderIn) -> @location(0) vec4<f32> {
    let size = max(u_rune.size, vec2<f32>(1.0, 1.0));
    let local = (in.uv - vec2<f32>(0.5, 0.5)) * size;
    let r = length(local);
    let is_dark = rune_param(0u);
    let active_angle = rune_param(1u);
    let disp_px = rune_param(2u);

    let dir = local / max(r, 0.001);
    let base = rune_sample_srgb(in.uv);
    if (base.a < 0.005) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    // Radial chromatic dispersion strongest near inner (42px) and outer (104-112px) glass arcs
    let near_outer = gauss(r, 104.0, 10.0) + gauss(r, 112.0, 8.0);
    let near_inner = gauss(r, 42.0, 6.0);
    let rim_band = clamp(near_outer + near_inner, 0.0, 1.0);
    let shift_uv = (dir * disp_px * (0.28 + 0.72 * rim_band)) / size;

    let s_r = rune_sample_srgb(clamp(in.uv - shift_uv, vec2<f32>(0.0), vec2<f32>(1.0)));
    let s_b = rune_sample_srgb(clamp(in.uv + shift_uv, vec2<f32>(0.0), vec2<f32>(1.0)));

    // Only apply dispersion where neighboring samples are inside glass (no bleeding into transparency)
    let r_ch = mix(base.r, s_r.r, clamp(s_r.a * 1.4, 0.0, 1.0));
    let g_ch = base.g;
    let b_ch = mix(base.b, s_b.b, clamp(s_b.a * 1.4, 0.0, 1.0));
    var rgb = vec3<f32>(r_ch, g_ch, b_ch);

    // Directional specular prism reflection on glass arcs
    let top_light = clamp(0.68 - 0.42 * dir.y - 0.14 * dir.x, 0.2, 1.15);
    let spec_r = gauss(r, 102.5, 2.2) * 0.22 + gauss(r, 43.2, 1.8) * 0.16;
    let spec_g = gauss(r, 103.5, 2.2) * 0.25 + gauss(r, 43.8, 1.8) * 0.18;
    let spec_b = gauss(r, 104.6, 2.4) * 0.34 + gauss(r, 44.5, 2.0) * 0.24;

    // Subtle prism boost near the active sector angle
    let ang = atan2(local.y, local.x);
    let ang_diff = abs(atan2(sin(ang - active_angle), cos(ang - active_angle)));
    let active_focus = exp(-ang_diff * ang_diff * 4.5);

    let prism = vec3<f32>(spec_r, spec_g, spec_b) * top_light * mix(0.55, 1.0, is_dark) * (1.0 + 0.45 * active_focus);
    rgb = rgb + prism * base.a;

    return rune_from_srgb(vec4<f32>(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)), base.a));
}
"#;

static PANEL_SPEC: OnceLock<ShaderSpec> = OnceLock::new();
static RING_SPEC: OnceLock<ShaderSpec> = OnceLock::new();

pub fn panel_shader(dark: bool) -> ElementShader {
    let spec = PANEL_SPEC.get_or_init(|| ShaderSpec::new(PANEL_WGSL));
    ElementShader::new(spec)
        .uniform_f32(20.0) // corner_radius
        .uniform_f32(if dark { 1.0 } else { 0.0 })
        .uniform_f32(0.78) // rim_strength (prism-lens calibrated)
        .uniform_f32(1.6) // dispersion_px
}

pub fn ring_shader(dark: bool, active_angle: f32) -> ElementShader {
    let spec = RING_SPEC.get_or_init(|| ShaderSpec::new(RING_WGSL));
    ElementShader::new(spec)
        .uniform_f32(if dark { 1.0 } else { 0.0 })
        .uniform_f32(active_angle)
        .uniform_f32(1.85) // radial chromatic dispersion_px
}
