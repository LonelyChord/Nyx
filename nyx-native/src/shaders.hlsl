// Nyx Native D3D11 HLSL Shaders:
// - VS_Rect: zero-vertex-buffer screen/sub-rect quad shader
// - PS_Aurora: 384x384 FP16 living multi-current rotating album cover aurora
// - PS_BlurH / PS_BlurV: 13-tap bilinear-optimized separable Gaussian blur
// - PS_AuroraPresent: crossfade + TPDF IGN dithering + borderless Squircle window mask
// - PS_LiquidGlass: AM-Light optical Liquid Glass (curved bezel refraction, RGB dispersion,
//   Beer-Lambert tint, adaptive bright-media dimming, vertical-only specular rims, adaptive hairline)
// - PS_DirectionalCoverShadow: zero-top-halo dual-layer directional cover elevation shadow

cbuffer RectCB : register(b0) {
    float4 u_rect_ndc;   // (x0, y0, x1, y1) in NDC [-1, 1]
    float4 u_uv_rect;    // (u0, v0, u1, v1)
    float4 u_p0;         // shader-specific params 0
    float4 u_p1;         // shader-specific params 1
    float4 u_p2;         // shader-specific params 2
    float4 u_p3;         // shader-specific params 3
    float4 u_p4;         // shader-specific params 4
    float4 u_p5;         // shader-specific params 5
};

Texture2D g_tex0 : register(t0);
Texture2D g_tex1 : register(t1);
SamplerState g_linear : register(s0);

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
    float2 local_uv : TEXCOORD1;
};

VSOut VS_Rect(uint vid : SV_VertexID) {
    // 0: TL, 1: TR, 2: BL, 3: BR (D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP)
    float2 corner = float2((vid & 1) ? 1.0 : 0.0, (vid & 2) ? 1.0 : 0.0);
    VSOut o;
    float x = lerp(u_rect_ndc.x, u_rect_ndc.z, corner.x);
    float y = lerp(u_rect_ndc.y, u_rect_ndc.w, corner.y);
    o.pos = float4(x, y, 0.0, 1.0);
    o.uv = lerp(u_uv_rect.xy, u_uv_rect.zw, corner);
    o.local_uv = corner;
    return o;
}

// ---- Dithering & Squircle SDF Utilities ----

float ign(float2 p) {
    return frac(52.9829189 * frac(dot(p, float2(0.06711056, 0.00583715))));
}

float tpdf_dither(float2 pixel_pos, float salt) {
    float2 p = pixel_pos + float2(salt, salt * 0.73);
    float r1 = ign(p);
    float r2 = ign(p + float2(5.588238, 7.123456));
    return (r1 + r2 - 1.0) / 255.0;
}

// Continuous-curvature Apple Squircle SDF that seamlessly converges to exact circles/capsules!
float sd_squircle(float2 p, float2 half_size, float r) {
    float min_h = min(half_size.x, half_size.y);
    float rr = min(r, min_h);
    float2 inner = max(half_size - float2(rr, rr), float2(0.0, 0.0));
    float2 q = abs(p) - inner;
    float2 qp = max(q, float2(0.0, 0.0));
    // Smoothly converge to n = 2.0 (true circle/capsule) for circular buttons & pill capsules,
    // and silky n = 2.65 for Apple squircle covers & windows!
    float pill_ratio = saturate(rr / max(min_h, 0.001));
    float n = lerp(2.65, 2.0, smoothstep(0.45, 0.85, pill_ratio));
    float d_corner = pow(pow(qp.x, n) + pow(qp.y, n), 1.0 / n);
    float d_inside = min(max(q.x, q.y), 0.0);
    return d_inside + d_corner - rr;
}

float2 rot2(float2 p, float a) {
    float s = sin(a);
    float c = cos(a);
    return float2(p.x * c - p.y * s, p.x * s + p.y * c);
}

// ---- 1. FP16 Multi-Current Rotating Aurora Generator ----
// u_p0: (phase, is_light, has_art, saturation_boost)
// u_p1: (accent1.rgb, 1.0)
// u_p2: (accent2.rgb, 1.0)
float4 PS_Aurora(VSOut i) : SV_Target {
    float phase = u_p0.x;
    float is_light = u_p0.y;
    float has_art = u_p0.z;
    float2 p = i.local_uv - 0.5;

    float3 col;
    if (has_art > 0.5) {
        // Base overscaled slowly rotating album cover
        float2 uv0 = rot2(p * 0.72, phase * 0.14) + 0.5;
        float3 c0 = g_tex0.Sample(g_linear, uv0).rgb;

        // 3 counter-orbiting radial-feathered cover currents (AM-Light signature living depth!)
        float2 o1 = float2(sin(phase * 0.23) * 0.18, cos(phase * 0.19) * 0.16);
        float2 uv1 = rot2((p - o1) * 0.64, -phase * 0.21 + 1.1) + 0.5;
        float w1 = exp(-dot(p - o1, p - o1) * 3.8);
        float3 c1 = g_tex0.Sample(g_linear, uv1).rgb;

        float2 o2 = float2(cos(phase * 0.17) * -0.20, sin(phase * 0.27) * 0.18);
        float2 uv2 = rot2((p - o2) * 0.58, phase * 0.26 + 2.4) + 0.5;
        float w2 = exp(-dot(p - o2, p - o2) * 3.4);
        float3 c2 = g_tex0.Sample(g_linear, uv2).rgb;

        float2 o3 = float2(sin(phase * 0.31 + 1.5) * 0.16, cos(phase * 0.22 + 0.8) * -0.19);
        float2 uv3 = rot2((p - o3) * 0.68, -phase * 0.16 + 4.1) + 0.5;
        float w3 = exp(-dot(p - o3, p - o3) * 4.2);
        float3 c3 = g_tex0.Sample(g_linear, uv3).rgb;

        float wsum = 1.0 + 0.65 * w1 + 0.55 * w2 + 0.45 * w3;
        col = (c0 + c1 * (0.65 * w1) + c2 * (0.55 * w2) + c3 * (0.45 * w3)) / wsum;

        // Accent palette breathing orbs
        float2 orb1 = float2(-0.26 + sin(phase * 0.31) * 0.12, -0.22 + cos(phase * 0.25) * 0.10);
        float2 orb2 = float2(0.28 + cos(phase * 0.27) * 0.12, 0.24 + sin(phase * 0.29) * 0.10);
        float g1 = exp(-dot(p - orb1, p - orb1) * 5.2);
        float g2 = exp(-dot(p - orb2, p - orb2) * 4.8);
        col = lerp(col, max(col, u_p1.rgb), g1 * 0.24);
        col = lerp(col, max(col, u_p2.rgb), g2 * 0.20);
    } else {
        // Elegant default indigo-violet obsidian aurora when idle
        float2 orb1 = float2(-0.24 + sin(phase * 0.25) * 0.10, -0.20 + cos(phase * 0.20) * 0.08);
        float2 orb2 = float2(0.26 + cos(phase * 0.22) * 0.10, 0.22 + sin(phase * 0.24) * 0.08);
        float g1 = exp(-dot(p - orb1, p - orb1) * 4.5);
        float g2 = exp(-dot(p - orb2, p - orb2) * 4.2);
        col = float3(0.055, 0.058, 0.082) + u_p1.rgb * (g1 * 0.32) + u_p2.rgb * (g2 * 0.26);
    }

    float luma = dot(col, float3(0.299, 0.587, 0.114));
    if (is_light > 0.5) {
        // Airy luminous pastel wash for Light Theme
        float3 sat = saturate(lerp(float3(luma, luma, luma), col, 1.65)) * 1.12;
        col = lerp(float3(0.955, 0.965, 0.992), sat, 0.34);
    } else {
        // Moody jewel-saturated velvet obsidian for Dark Theme
        float3 sat = saturate(lerp(float3(luma, luma, luma), col, 2.08));
        sat = saturate((sat - 0.5) * 1.14 + 0.5);
        // Sculpt brightness smoothly so bright yellow/white covers stay deep & luxurious
        float gain = lerp(0.50, 0.36, smoothstep(0.35, 0.85, luma));
        col = sat * gain;
        // Soft radial vignette
        float r2 = dot(p, p);
        col *= saturate(1.06 - r2 * 0.45);
    }
    return float4(max(col, 0.0), 1.0);
}

// ---- 2. Separable 13-Tap Bilinear Gaussian Blur ----
// u_p0: (texel_dx, texel_dy, radius_scale, 0)
float4 PS_Blur(VSOut i) : SV_Target {
    static const float offsets[4] = { 0.0, 1.4117647, 3.2941176, 5.1764706 };
    static const float weights[4] = { 0.19648255, 0.29690696, 0.09447040, 0.01038136 };
    float2 step_uv = u_p0.xy * u_p0.z;
    float4 acc = g_tex0.Sample(g_linear, i.uv) * weights[0];
    [unroll]
    for (int k = 1; k < 4; k++) {
        float2 d = step_uv * offsets[k];
        acc += g_tex0.Sample(g_linear, i.uv + d) * weights[k];
        acc += g_tex0.Sample(g_linear, i.uv - d) * weights[k];
    }
    return acc;
}

// ---- 3. Full-Window Aurora Present + TPDF Dither + Borderless Window Squircle Mask ----
// u_p0: (crossfade_t, is_light, cinema_t, window_radius_px)
// u_p1: (viewport_w, viewport_h, ambient_enabled, 0)
float4 PS_AuroraPresent(VSOut i) : SV_Target {
    float fade_t = saturate(u_p0.x);
    float is_light = u_p0.y;
    float cin_t = saturate(u_p0.z);
    float win_r = u_p0.w;
    float2 vp = u_p1.xy;
    float amb_on = u_p1.z;

    float3 base_col = (is_light > 0.5) ? float3(0.945, 0.955, 0.985) : float3(0.042, 0.044, 0.056);
    float3 col = base_col;
    if (amb_on > 0.5) {
        float3 prev_c = g_tex1.Sample(g_linear, i.uv).rgb;
        float3 cur_c  = g_tex0.Sample(g_linear, i.uv).rgb;
        float3 aur = lerp(prev_c, cur_c, fade_t);
        float blend = (is_light > 0.5) ? lerp(0.86, 0.78, cin_t) : lerp(0.95, 1.0, cin_t);
        col = lerp(base_col, aur, blend);
    }

    // Subtle vertical depth vignette
    float y = i.local_uv.y;
    if (is_light > 0.5) {
        col = lerp(col, float3(0.96, 0.97, 0.995), y * 0.18);
    } else {
        float vig = lerp(0.08, lerp(0.32, 0.18, cin_t), y);
        col = lerp(col, float3(0.032, 0.034, 0.044), vig);
    }

    // TPDF Interleaved Gradient Noise dithering (±1 LSB -> ZERO 8-bit color banding!)
    col = saturate(col + tpdf_dither(i.pos.xy, 13.7));

    // Continuous-curvature Apple Squircle window mask (premultiplied alpha for DirectComposition!)
    float alpha = 1.0;
    if (win_r > 0.5) {
        float2 p = i.pos.xy - vp * 0.5;
        float sd = sd_squircle(p, vp * 0.5, win_r);
        alpha = saturate(0.5 - sd);
    }
    return float4(col * alpha, alpha);
}

// ---- 4. AM-Light True Optical Liquid Glass Pixel Shader ----
// t0 = half-res blurred live backdrop, t1 = sharper live backdrop
// u_p0: (rect_x, rect_y, rect_w, rect_h) in physical pixels
// u_p1: (radius_px, viewport_w, viewport_h, dpr)
// u_p2: (is_light, tint_strength, refraction_px, dispersion_px)
// u_p3: (tint_r, tint_g, tint_b, extra_glow)
// u_p4: (accent_r, accent_g, accent_b, accent_mix)
float4 PS_LiquidGlass(VSOut i) : SV_Target {
    float2 rect_pos = u_p0.xy;
    float2 rect_sz  = u_p0.zw;
    float radius    = u_p1.x;
    float2 vp       = u_p1.yz;
    float dpr       = max(u_p1.w, 1.0);
    float is_light  = u_p2.x;
    float tint_amt  = u_p2.y;
    float refr_px   = u_p2.z * dpr;
    float disp_px   = u_p2.w * dpr;
    float3 tint_col = u_p3.xyz;
    float extra_glow = u_p3.w;

    float2 half_sz = rect_sz * 0.5;
    float2 local_p = i.pos.xy - (rect_pos + half_sz);
    float sd = sd_squircle(local_p, half_sz, radius);
    float mask = saturate(0.5 - sd);
    if (mask <= 0.001) {
        discard;
    }

    // Smooth inward curved bezel profile & surface normal (AM-Light effMinH clamping)
    float eff_bezel = min(min(half_sz.x, half_sz.y), 36.0 * dpr);
    float depth = saturate(-sd / max(eff_bezel, 1.0));
    // Smooth finite-difference SDF gradient for exact superellipse normal
    float eps = 1.0;
    float2 grad = float2(
        sd_squircle(local_p + float2(eps, 0.0), half_sz, radius) - sd_squircle(local_p - float2(eps, 0.0), half_sz, radius),
        sd_squircle(local_p + float2(0.0, eps), half_sz, radius) - sd_squircle(local_p - float2(0.0, eps), half_sz, radius)
    );
    float glen = max(length(grad), 1e-4);
    float2 normal = grad / glen; // points outward from capsule edge

    // Curved lens profile: strong refraction near curved rim, gentle flattening in center
    float rim_curve = pow(1.0 - depth, 2.2);
    float2 screen_uv = i.pos.xy / vp;
    float2 refr_uv = -normal * (rim_curve * refr_px) / vp;
    float2 disp_uv = -normal * (rim_curve * disp_px) / vp;

    // Clamped RGB chromatic dispersion on curved bezel rim
    float2 uv_r = clamp(screen_uv + refr_uv + disp_uv, float2(0.002, 0.002), float2(0.998, 0.998));
    float2 uv_g = clamp(screen_uv + refr_uv,           float2(0.002, 0.002), float2(0.998, 0.998));
    float2 uv_b = clamp(screen_uv + refr_uv - disp_uv, float2(0.002, 0.002), float2(0.998, 0.998));

    // Blend deeply blurred body + slightly crisper rim refraction for liquid optical clarity
    float3 blur_rgb = float3(
        g_tex0.Sample(g_linear, uv_r).r,
        g_tex0.Sample(g_linear, uv_g).g,
        g_tex0.Sample(g_linear, uv_b).b
    );
    float3 sharp_rgb = float3(
        g_tex1.Sample(g_linear, uv_r).r,
        g_tex1.Sample(g_linear, uv_g).g,
        g_tex1.Sample(g_linear, uv_b).b
    );
    float3 refracted = lerp(blur_rgb, sharp_rgb, rim_curve * 0.26);

    // Subtle vibrancy lift inside optical glass
    float bg_luma = dot(refracted, float3(0.299, 0.587, 0.114));
    refracted = saturate(lerp(float3(bg_luma, bg_luma, bg_luma), refracted, 1.18));

    // Beer-Lambert absorption tint + Apple HIG bright-media adaptive dimming
    float3 glass;
    if (is_light > 0.5) {
        float adapt = lerp(0.0, 0.12, smoothstep(0.75, 0.20, bg_luma));
        glass = lerp(refracted, tint_col, saturate(tint_amt + adapt));
        // Subtle cool-white inner luminescence
        glass = saturate(glass + float3(0.04, 0.045, 0.055) * (1.0 - depth * 0.5));
    } else {
        // When bright album art scrolls behind dark glass, deepen absorption to protect white controls
        float adapt_dim = smoothstep(0.32, 0.85, bg_luma) * 0.24;
        float absorb = saturate(tint_amt + adapt_dim);
        glass = lerp(refracted, tint_col, absorb);
        // Subtle dynamic album accent breathing tint
        glass = lerp(glass, u_p4.rgb, u_p4.w * 0.08);
    }

    // Strictly vertical optical specular rim arcs (lightDir = (0, -1): bright top, soft bottom bounce, quiet sides!)
    float top_facing = saturate(-normal.y);
    float bot_facing = saturate(normal.y);
    float rim_band   = exp(-max(-sd, 0.0) / (2.2 * dpr));
    float inner_wash = smoothstep(0.0, 1.0, (1.0 - saturate((local_p.y + half_sz.y) / (26.0 * dpr))));

    float top_arc = pow(top_facing, 2.2) * rim_band;
    float bot_arc = pow(bot_facing, 2.4) * rim_band;

    // Per-pixel luminance-adaptive hairline border (0.75px crisp optical rim)
    float hairline = smoothstep(1.35 * dpr, 0.0, abs(sd + 0.45 * dpr));

    if (is_light > 0.5) {
        glass += float3(1.0, 1.0, 1.0) * (top_arc * 0.52 + inner_wash * 0.14);
        glass += float3(0.88, 0.91, 0.98) * (bot_arc * 0.18);
        float border_a = lerp(0.16, 0.45, top_facing);
        float3 border_c = lerp(float3(0.08, 0.10, 0.18), float3(1.0, 1.0, 1.0), top_facing);
        glass = lerp(glass, border_c, hairline * border_a);
    } else {
        float spec_boost = lerp(0.34, 0.50, smoothstep(0.05, 0.45, bg_luma)) + extra_glow * 0.12;
        glass += float3(1.0, 1.0, 1.0) * (top_arc * spec_boost + inner_wash * 0.055);
        glass += float3(0.82, 0.88, 1.0) * (bot_arc * 0.14);
        float border_luma = lerp(0.11, 0.34, pow(top_facing, 1.6)) + pow(bot_facing, 2.2) * 0.08;
        glass += float3(1.0, 1.0, 1.0) * (hairline * border_luma);
    }

    glass = saturate(glass + tpdf_dither(i.pos.xy, 29.3));
    mask *= u_p5.x; // panel opacity
    return float4(glass * mask, mask);
}

// ---- 5. AM-Light Zero-Top-Halo Directional Cover Elevation Shadow ----
// u_p0: (cover_x, cover_y, cover_w, cover_h) in physical pixels
// u_p1: (radius_px, scale, is_light, has_accent)
// u_p2: (accent_r, accent_g, accent_b, opacity_mult)
float4 PS_DirectionalCoverShadow(VSOut i) : SV_Target {
    float2 cov_pos = u_p0.xy;
    float2 cov_sz  = u_p0.zw;
    float radius   = u_p1.x;
    float s        = max(u_p1.y, 0.25);
    float is_light = u_p1.z;
    float has_acc  = u_p1.w;
    float3 acc_rgb = u_p2.xyz;
    float op_mult  = u_p2.w;

    float2 half_sz = cov_sz * 0.5;
    float2 center  = cov_pos + half_sz;

    // Vertical directional mask: 0% halo above the cover's top edge!
    float rel_y = (i.pos.y - cov_pos.y) / max(cov_sz.y, 1.0);
    float dir_mask = smoothstep(0.02, 0.24, rel_y);

    // Close contact shadow (tight, crisp grounding)
    float2 p_close = i.pos.xy - (center + float2(0.0, 7.0 * s));
    float d_close  = max(sd_squircle(p_close, half_sz - float2(2.0 * s, 2.0 * s), radius), 0.0);
    float s_close  = exp(-(d_close * d_close) / max(2.0 * (10.0 * s) * (10.0 * s), 1.0));

    // Far ambient elevation shadow (deep physical lift)
    float2 p_far = i.pos.xy - (center + float2(0.0, 22.0 * s));
    float d_far  = max(sd_squircle(p_far, half_sz - float2(6.0 * s, 6.0 * s), radius), 0.0);
    float s_far  = exp(-(d_far * d_far) / max(2.0 * (28.0 * s) * (28.0 * s), 1.0));

    float a_close = (is_light > 0.5) ? 0.14 : 0.44;
    float a_far   = (is_light > 0.5) ? 0.16 : 0.56;
    float shadow_a = saturate(s_close * a_close + s_far * a_far) * dir_mask * op_mult;

    float3 col = (is_light > 0.5) ? float3(0.06, 0.09, 0.17) : float3(0.0, 0.0, 0.0);
    if (has_acc > 0.5) {
        float2 p_acc = i.pos.xy - (center + float2(0.0, 16.0 * s));
        float d_acc  = max(sd_squircle(p_acc, half_sz - float2(4.0 * s, 4.0 * s), radius), 0.0);
        float s_acc  = exp(-(d_acc * d_acc) / max(2.0 * (24.0 * s) * (24.0 * s), 1.0));
        float acc_w  = s_acc * ((is_light > 0.5) ? 0.14 : 0.24) * dir_mask * op_mult;
        col = lerp(col, acc_rgb, saturate(acc_w / max(shadow_a + acc_w, 1e-4)));
        shadow_a = saturate(shadow_a + acc_w * 0.45);
    }

    shadow_a = saturate(shadow_a + tpdf_dither(i.pos.xy, 41.9) * 0.5);
    return float4(col * shadow_a, shadow_a);
}
