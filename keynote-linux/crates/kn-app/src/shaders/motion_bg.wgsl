// Keynote's Dynamic Backgrounds on the graphics card: a line-for-line copy of
// kn-render/src/motion.rs (pixel() and post()), which stays the reference. A change there must be
// made here too; motion_gpu.rs's tests compare the two pictures.

struct MotionUniforms {
    meta0: vec4<f32>,   // [fam_id, t, t_real, aspect]
    meta1: vec4<f32>,   // [w, h, stop_count, 0.0]
    shared0: vec4<f32>, // [speed, scale, angle_rad, contrast]
    shared1: vec4<f32>, // [brightness, saturation, gamma, grain]
    shared2: vec4<f32>, // [grain_speed, palette_offset, amp, octaves]
    noise0: vec4<f32>,  // [noise_scale, noise_speed, movement, fog_distance]
    noise1: vec4<f32>,  // [fog_power, zoom, density, wave_amp]
    wave0: vec4<f32>,   // [envelope, y_offset, blur, opacity]
    wave1: vec4<f32>,   // [offset, multiply_flag, 0.0, 0.0]
    bg_color: vec4<f32>,
    stops: array<vec4<f32>, 16>, // [.xyz = rgb, .w = fraction]
};

@group(0) @binding(0)
var<uniform> u: MotionUniforms;

// one triangle covering the whole texture
@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(pos[vi], 0.0, 1.0);
}

fn rust_fract(x: f32) -> f32 {
    return x - trunc(x);
}

fn smoothstep_kn(e0: f32, e1: f32, x: f32) -> f32 {
    let k = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return k * k * (3.0 - 2.0 * k);
}

fn hash_i(x: i32, y: i32) -> f32 {
    let ux = bitcast<u32>(x);
    let uy = bitcast<u32>(y);
    var h = (ux * 0x8da6b343u) ^ (uy * 0xd8163841u);
    h = h ^ (h >> 13u);
    h = h * 0x85ebca6bu;
    h = h ^ (h >> 16u);
    return f32(h & 0xffffu) / 65535.0;
}

fn noise2(x: f32, y: f32) -> f32 {
    let xi_f = floor(x);
    let yi_f = floor(y);
    let fx = x - xi_f;
    let fy = y - yi_f;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let xi = i32(xi_f);
    let yi = i32(yi_f);
    let a = hash_i(xi, yi);
    let b = hash_i(xi + 1, yi);
    let c = hash_i(xi, yi + 1);
    let d = hash_i(xi + 1, yi + 1);
    return a + (b - a) * ux + (c - a) * uy + (a - b - c + d) * ux * uy;
}

fn fbm(x_in: f32, y_in: f32, octaves: f32) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var x = x_in;
    var y = y_in;
    let n = i32(ceil(octaves));
    let fl = floor(octaves);
    let fr = max(rust_fract(octaves), 0.001);
    var norm = 0.0;
    for (var i = 0; i < 6; i = i + 1) {
        if (i >= n) {
            break;
        }
        let w = select(fr, 1.0, f32(i) < fl);
        v = v + a * w * noise2(x, y);
        norm = norm + a * w;
        a = a * 0.5;
        let nx = x * 1.6 + y * 1.2;
        let ny = -x * 1.2 + y * 1.6;
        x = nx + 17.3;
        y = ny + 9.1;
    }
    return v / max(norm, 1e-4);
}

fn palette_at(x: f32) -> vec3<f32> {
    let count = i32(u.meta1.z);
    if (count <= 0) {
        return vec3<f32>(0.2, 0.3, 0.8);
    }
    if (x <= u.stops[0].w) {
        return u.stops[0].xyz;
    }
    for (var i = 1; i < 16; i = i + 1) {
        if (i >= count) {
            break;
        }
        let prev = u.stops[i - 1];
        let curr = u.stops[i];
        if (x <= curr.w) {
            let k = clamp((x - prev.w) / max(curr.w - prev.w, 1e-5), 0.0, 1.0);
            let ks = k * k * (3.0 - 2.0 * k);
            return mix(prev.xyz, curr.xyz, ks);
        }
    }
    return u.stops[count - 1].xyz;
}

fn eval_pixel(u_coord: f32, v_coord: f32, x_px: f32) -> vec3<f32> {
    let fam = i32(u.meta0.x + 0.5);
    let t = u.meta0.y;
    let aspect = u.meta0.w;
    let h_px = u.meta1.y;
    let speed = u.shared0.x;
    let scale = u.shared0.y;
    let angle_rad = u.shared0.z;
    let palette_offset = u.shared2.y;
    let amp = u.shared2.z;
    let noise_scale = u.noise0.x;
    let noise_speed = u.noise0.y;
    let opacity = u.wave0.w;
    let offset = u.wave1.x;

    // 0: Linear
    if (fam == 0) {
        let dx = cos(angle_rad);
        let dy = -sin(angle_rad);
        let px = (u_coord - 0.5) * aspect;
        let py = v_coord - 0.5;
        let s = 1.0 / max(scale, 0.2);
        let warp = fbm(px * 0.9 + t * 0.09 * speed / 40.0, py * 0.9 - t * 0.07 * speed / 40.0, 2.0) - 0.5;
        let along = (px * dx + py * dy) / max(aspect, 1.0) * s * 1.1 + 0.55 + warp * 0.3;
        let flow = sin(t * speed * 0.006) * (0.15 + 0.1 * min(scale, 3.0));
        let x_clamped = clamp(along + flow + palette_offset, -0.5, 1.5);
        var x = x_clamped;
        if (x < 0.0) {
            x = -x;
        } else if (x > 1.0) {
            x = 2.0 - x;
        }
        return palette_at(x);
    }

    // 3: Diffusion
    if (fam == 3) {
        let px = (u_coord - 0.5) * aspect * scale * 0.55;
        let py = (v_coord - 0.5) * scale * 0.55;
        let ts = t * 0.09 * (noise_speed + speed * 0.01);
        let q0 = fbm(px + ts, py - ts * 0.7, 2.0);
        let q1 = fbm(px - ts * 0.6 + 5.2, py + ts + 1.3, 2.0);
        let n = fbm(px * 0.7 + q0 * amp * 0.45, py * 0.7 + q1 * amp * 0.45, 2.0);
        return palette_at(clamp((n - 0.2) * 1.7, 0.0, 1.0));
    }

    // 6: Spheres
    if (fam == 6) {
        let px = u_coord * aspect;
        let py = v_coord;
        var c = palette_at(0.5);
        var picks = array<f32, 3>(1.0, 0.75, 0.25);
        let ts = t * max(speed * 0.004, 0.03) + offset;
        let edge = 2.0 / h_px;
        for (var l = 0; l < 3; l = l + 1) {
            let fl = f32(l);
            var field = 0.0;
            let lx = aspect * (0.5 + 0.4 * sin(ts * 0.31 + fl * 2.4));
            let ly = 0.5 + 0.4 * cos(ts * 0.23 + fl * 1.7);
            for (var b = 0; b < 4; b = b + 1) {
                let fb = f32(b) + fl * 4.0;
                let cx = lx + 0.35 * sin(ts * (0.7 + 0.13 * fb) + fb * 2.1);
                let cy = ly + 0.3 * cos(ts * (0.5 + 0.11 * fb) + fb * 1.3);
                let r = 0.13 + 0.1 * rust_fract(fb * 0.77) * clamp(noise_scale / 5.0, 0.5, 1.5);
                let dx = px - cx;
                let dy = py - cy;
                let d2 = dx * dx + dy * dy;
                field = field + (r * r) / max(d2, 1e-4);
            }
            let cover = smoothstep_kn(1.0 - edge * 3.0, 1.0 + edge * 3.0, field);
            if (cover > 0.0) {
                c = mix(c, palette_at(picks[l]), cover * (0.75 + 0.25 * min(opacity, 1.0)));
            }
        }
        return c;
    }

    // 1: Terrain (broad hills when noise_scale < 0.5)
    if (fam == 1 && noise_scale < 0.5) {
        let drift = t * 0.12 * (u.noise0.z / 100.0);
        let morph = t * 0.05 * sqrt(max(noise_speed, 0.5));
        let amp_hill = clamp(amp / 4.0, 0.15, 2.0);
        let u_col = x_px / u.meta1.x - 0.5;
        let h_val = fbm(u_col * aspect * 0.55 + drift + 3.1, 0.7 + morph, 2.0) - 0.5;
        let r = 0.56 - u_col * 0.08 - h_val * amp_hill * 1.2;
        let soft = 0.03 + u.wave0.z * 0.02;
        let sky_top = mix(palette_at(0.0), palette_at(0.25), 0.1);
        let sky_bottom = mix(palette_at(0.0), palette_at(0.25), 0.16);
        let glow = exp(-max(r - v_coord, 0.0) / 0.09) * 0.35;
        let sky = mix(mix(sky_top, sky_bottom, v_coord), palette_at(0.25), glow);
        let d = clamp((v_coord - r) / max(1.0 - r, 0.05), 0.0, 1.0);
        let ground = palette_at(0.25 + pow(d, 1.5) * 0.5);
        return mix(sky, ground, smoothstep_kn(r - soft, r + soft, v_coord));
    }

    // 1: Terrain (28 ridges) or 2: Flyover
    if (fam == 1 || fam == 2) {
        let is_fly = fam == 2;
        let movement = u.noise0.z;
        let fly = select(
            0.0,
            t * 0.04 * (max(abs(movement), 20.0) / 100.0) * max(select(-1.0, 1.0, movement >= 0.0), 0.5),
            is_fly
        );
        let drift = t * 0.12 * (movement / 100.0);
        let morph = t * 0.05 * sqrt(max(noise_speed, 0.5));
        let sky_top = palette_at(0.0);
        let sky_bottom = mix(palette_at(0.0), palette_at(0.2), 0.5);
        let freq = clamp(noise_scale / 4.0, 1.1, 3.0) * clamp(u.noise1.y / 50.0, 0.5, 2.0);
        let amp_ridge = clamp(amp / 4.0, 0.15, 2.0);
        let oct = max(u.shared2.w * 0.5, 1.0);
        let w_px = u.meta1.x;
        let x_a = max(x_px - 2.0, 0.0);
        let x_b = min(x_px + 2.0, w_px - 1.0);
        let u_x = x_px / w_px - 0.5;
        let u_a = x_a / w_px - 0.5;
        let u_b = x_b / w_px - 0.5;
        let fog_dist = max(u.noise0.w, 0.2);
        let fog_pow = max(u.noise1.x, 1.0) / 4.0;
        let horizon = select(0.42, 0.30, is_fly);

        var c = mix(sky_top, sky_bottom, v_coord);
        for (var i = 0; i < 28; i = i + 1) {
            var d = 1.0 - (f32(i) + 0.5) / 28.0;
            var pass_id = 0.0;
            if (is_fly) {
                let z = d + fly;
                pass_id = floor(z);
                d = z - pass_id;
            }
            let persp = 1.0 / (0.35 + d * 2.2);
            let base = horizon + (1.0 - d) * (1.0 - horizon) * 0.95;
            let seed = f32(i) * 7.31 + pass_id * 3.7;
            let k_x = aspect * freq * (0.25 + d * 1.6) * 3.0;
            let ny = seed * 0.37 + morph;
            let r = base - max(fbm(u_x * k_x + seed + drift, ny, oct) - 0.3, 0.0) * amp_ridge * persp * 0.32;
            let cover = smoothstep_kn(r - 0.004, r + 0.004, v_coord) *
                select(1.0, clamp(min((1.0 - d) * 6.0, d * 12.0), 0.0, 1.0), is_fly);
            if (cover > 0.0) {
                let r_a = base - max(fbm(u_a * k_x + seed + drift, ny, oct) - 0.3, 0.0) * amp_ridge * persp * 0.32;
                let r_b = base - max(fbm(u_b * k_x + seed + drift, ny, oct) - 0.3, 0.0) * amp_ridge * persp * 0.32;
                let lt = clamp(1.0 + (r_a - r_b) * w_px * 0.02, 0.6, 1.35);
                let near = 1.0 - d;
                let col_idx = select(0.15 + 0.85 * near, 0.28 + 0.42 * near, is_fly);
                let fog = pow(clamp(d / fog_dist, 0.0, 1.0), fog_pow);
                let col = mix(palette_at(col_idx), sky_bottom, fog * 0.85);
                let shade = lt * (1.0 - min(max(v_coord - r, 0.0) * 0.6, 0.15));
                c = mix(c, col * shade, cover);
            }
        }
        return c;
    }

    // 4: Waves or 5: WavesSym
    if (fam == 4 || fam == 5) {
        let is_sym = fam == 5;
        let n = i32(clamp(round(u.noise1.z * 2.0), 3.0, 12.0));
        let soft = 0.004 + u.wave0.z * 0.05;
        let envelope = u.wave0.x;
        let y_offset = u.wave0.y;
        let wave_amp = u.noise1.w;
        let alpha = min(max(opacity, 0.15), 0.6);
        let multiply = u.wave1.y > 0.5;
        let u_col = x_px / u.meta1.x;
        // (squared by hand: WGSL's pow is undefined for a negative base)
        let e = 2.0 * u_col - 1.0;
        let env = select(1.0, max(1.0 - envelope * 0.5 * e * e, 0.2), envelope > 0.0);
        let a = (0.04 + 0.045 * min(wave_amp, 10.0)) * env;
        let center = select(0.62 - y_offset * 0.25, 0.5 - y_offset * 0.25, is_sym);

        var c = u.bg_color.xyz;
        for (var i = 0; i < 12; i = i + 1) {
            if (i >= n) {
                break;
            }
            let fi = f32(i);
            let col = palette_at((fi + 0.5) / f32(n));
            let k1 = 0.6 + rust_fract(fi * 0.37) * scale * 0.2;
            let k2 = 1.3 + rust_fract(fi * 0.61) * scale * 0.3;
            let ph = fi * 1.7 + offset + t * speed * 0.02 * (1.0 + fi * 0.13);
            let r = (sin(u_col * k1 * 3.0 + ph) * 0.6 + sin(u_col * k2 * 3.0 - ph * 1.3) * 0.4) * a;
            var cover = 0.0;
            if (is_sym) {
                let half = abs(r) + 0.02;
                cover = 1.0 - smoothstep_kn(half - soft, half + soft, abs(v_coord - center));
            } else {
                cover = smoothstep_kn(center + r - soft, center + r + soft, v_coord);
            }
            if (cover > 0.0) {
                let k = cover * alpha;
                c = select(mix(c, col, k), mix(c, c * col, k), multiply);
            }
        }
        return c;
    }

    return palette_at(u_coord);
}

fn post_grade(c_in: vec3<f32>, px_x: i32, px_y: i32) -> vec3<f32> {
    var c = c_in;
    let l = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let sat = clamp(u.shared1.y, 0.0, 2.0);
    let contrast = clamp(u.shared0.w, 0.3, 2.0);
    let brightness = u.shared1.x;
    let gamma_exp = pow(clamp(u.shared1.z, 0.3, 3.0), 0.5);
    c = vec3<f32>(l) + (c - vec3<f32>(l)) * (1.0 + (sat - 1.0) * 0.7);
    c = (c - vec3<f32>(0.5)) * (1.0 + (contrast - 1.0) * 0.6) + vec3<f32>(0.5 + brightness);
    c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(gamma_exp));

    let grain = u.shared1.w;
    if (grain > 0.0) {
        let t_real = u.meta0.z;
        let grain_speed = clamp(u.shared2.x, 0.0, 100.0);
        let frame = i32(floor(t_real * (6.0 + grain_speed * 0.18)));
        let g = (hash_i(px_x + frame * 7919, px_y - frame * 104729) - 0.5) * grain * 0.01;
        c = c + vec3<f32>(g);
    }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

// one texel of the w x h texture (pos is its centre, x + 0.5, y + 0.5, top-left origin). The
// texture holds gamma-encoded colour as plain bytes, as egui's own textures do, so the bytes are
// the CPU renderer's and egui scales it up the same way.
@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let px_x = floor(pos.x);
    let px_y = floor(pos.y);
    let u_coord = (px_x + 0.5) / u.meta1.x;
    let v_coord = (px_y + 0.5) / u.meta1.y;
    let raw = eval_pixel(u_coord, v_coord, px_x);
    let graded = post_grade(raw, i32(px_x), i32(px_y));
    return vec4<f32>(graded, 1.0);
}
