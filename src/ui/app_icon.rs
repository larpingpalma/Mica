use std::path::Path;

/// Render the custom **Mica** app icon at `size x size` RGBA with 4x supersampling.
///
/// Design: Windows 11 Fluent 2 inspired golden-amber folder back plate with a
/// translucent frosted sapphire-blue glass front plate, top specular highlight,
/// and subtle drop shadow.
pub fn render_app_icon_rgba(size: u32) -> Vec<u8> {
    let ss = 4u32;
    let hi = size * ss;
    let mut out = vec![0u8; (size * size * 4) as usize];

    for y in 0..size {
        for x in 0..size {
            let mut r_acc = 0.0f32;
            let mut g_acc = 0.0f32;
            let mut b_acc = 0.0f32;
            let mut a_acc = 0.0f32;

            for sy in 0..ss {
                for sx in 0..ss {
                    let u = (x * ss + sx) as f32 / hi as f32;
                    let v = (y * ss + sy) as f32 / hi as f32;
                    let [r, g, b, a] = sample_mica_logo(u, v);
                    r_acc += r * a;
                    g_acc += g * a;
                    b_acc += b * a;
                    a_acc += a;
                }
            }

            let samples = (ss * ss) as f32;
            let a = (a_acc / samples).clamp(0.0, 1.0);
            let (r, g, b) = if a_acc > 1e-5 {
                (
                    (r_acc / a_acc).clamp(0.0, 1.0),
                    (g_acc / a_acc).clamp(0.0, 1.0),
                    (b_acc / a_acc).clamp(0.0, 1.0),
                )
            } else {
                (0.0, 0.0, 0.0)
            };

            let idx = ((y * size + x) * 4) as usize;
            out[idx] = (r * 255.0 + 0.5) as u8;
            out[idx + 1] = (g * 255.0 + 0.5) as u8;
            out[idx + 2] = (b * 255.0 + 0.5) as u8;
            out[idx + 3] = (a * 255.0 + 0.5) as u8;
        }
    }

    out
}

/// Signed distance to a rounded rectangle centered at `(cx, cy)` with half-size `(hw, hh)`.
fn sd_rounded_rect(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hw + r;
    let qy = (py - cy).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

fn blend(dst: [f32; 4], src: [f32; 4]) -> [f32; 4] {
    let sa = src[3];
    let da = dst[3];
    let oa = sa + da * (1.0 - sa);
    if oa <= 1e-6 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let inv = 1.0 / oa;
    [
        (src[0] * sa + dst[0] * da * (1.0 - sa)) * inv,
        (src[1] * sa + dst[1] * da * (1.0 - sa)) * inv,
        (src[2] * sa + dst[2] * da * (1.0 - sa)) * inv,
        oa,
    ]
}

fn sample_mica_logo(u: f32, v: f32) -> [f32; 4] {
    let mut col = [0.0f32, 0.0, 0.0, 0.0];

    // 1. Soft drop shadow underneath the folder
    let d_shadow = sd_rounded_rect(u, v, 0.50, 0.58, 0.41, 0.29, 0.11);
    if d_shadow < 0.07 {
        let s = (1.0 - (d_shadow + 0.02) / 0.09).clamp(0.0, 1.0);
        let alpha = s * s * 0.32;
        col = blend(col, [0.0, 0.03, 0.08, alpha]);
    }

    // 2. Folder back plate with raised left tab (golden amber Fluent 2 gradient)
    let d_body_back = sd_rounded_rect(u, v, 0.50, 0.50, 0.42, 0.31, 0.095);
    let d_tab = sd_rounded_rect(u, v, 0.28, 0.25, 0.20, 0.11, 0.075);
    let d_back = d_body_back.min(d_tab);
    if d_back < 0.0 {
        let t = ((v - 0.14) / 0.68).clamp(0.0, 1.0);
        let r = lerp(0.99, 0.85, t);
        let g = lerp(0.80, 0.54, t);
        let b = lerp(0.28, 0.09, t);
        col = blend(col, [r, g, b, 1.0]);

        // Subtle warm highlight along the top edge of the tab
        if d_back > -0.022 && v < 0.34 {
            col = blend(col, [1.0, 0.96, 0.78, 0.35]);
        }
    }

    // 3. Crisp bright document sheet peeking inside the folder (adds depth)
    let d_sheet = sd_rounded_rect(u, v, 0.52, 0.39, 0.34, 0.16, 0.045);
    if d_sheet < 0.0 {
        let t = ((v - 0.24) / 0.20).clamp(0.0, 1.0);
        let w = lerp(0.98, 0.88, t);
        col = blend(col, [w, w, (w + 0.02).min(1.0), 0.94]);
    }

    // 4. Frosted sapphire-blue glass front plate (the "Mica" signature!)
    let d_front = sd_rounded_rect(u, v, 0.50, 0.585, 0.425, 0.255, 0.095);
    if d_front < 0.0 {
        let diag = (u * 0.55 + v * 0.85 - 0.45).clamp(0.0, 1.0);
        // Frosted cyan -> deep Fluent Windows blue gradient
        let r = lerp(0.32, 0.02, diag);
        let g = lerp(0.80, 0.39, diag);
        let b = lerp(1.00, 0.82, diag);
        col = blend(col, [r, g, b, 0.86]);

        // Subtle diagonal frosted sheen across the upper-left glass
        let sheen_band = 1.0 - ((u * 0.72 + v * 0.95 - 0.72).abs() / 0.26).clamp(0.0, 1.0);
        if sheen_band > 0.0 {
            col = blend(col, [0.85, 0.96, 1.0, sheen_band * 0.20]);
        }

        // Crisp smooth specular rim around the top of the glass front plate
        if d_front > -0.018 {
            let rim_fade = (1.0 - (v - 0.33) / 0.22).clamp(0.0, 1.0);
            let rim_alpha = 0.14 + rim_fade * 0.48;
            col = blend(col, [0.92, 0.98, 1.0, rim_alpha]);
        }

        // Clean centered Windows 11-inspired frosted 4-pane glass mark (no overhang)
        let gap = 0.016;
        let sq = 0.088;
        let off = sq * 0.5 + gap * 0.5;
        let cx = 0.50;
        let cy = 0.60;
        let panes = [
            (cx - off, cy - off, 0.36),
            (cx + off, cy - off, 0.25),
            (cx - off, cy + off, 0.23),
            (cx + off, cy + off, 0.16),
        ];
        for (px, py, alpha) in panes {
            let dp = sd_rounded_rect(u, v, px, py, sq * 0.5, sq * 0.5, 0.012);
            if dp < 0.0 {
                col = blend(col, [1.0, 1.0, 1.0, alpha]);
            }
        }
    }

    col
}

/// Write `assets/mica.png` (256x256) and a multi-resolution `assets/mica.ico`
/// (16, 32, 48, 256 px PNG-encoded frames).
#[allow(dead_code)]
pub fn write_icon_assets(assets_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(assets_dir).map_err(|e| e.to_string())?;

    // Save 256x256 PNG logo
    let png_256 = encode_png_rgba(256, &render_app_icon_rgba(256))?;
    std::fs::write(assets_dir.join("mica.png"), &png_256).map_err(|e| e.to_string())?;

    // Build multi-resolution ICO using standard PNG-in-ICO frames (supported since Vista)
    let sizes = [16u32, 32, 48, 256];
    let mut frames = Vec::with_capacity(sizes.len());
    for &sz in &sizes {
        let png = if sz == 256 {
            png_256.clone()
        } else {
            encode_png_rgba(sz, &render_app_icon_rgba(sz))?
        };
        frames.push((sz, png));
    }

    let mut ico = Vec::new();
    // ICONDIR header (6 bytes)
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&(frames.len() as u16).to_le_bytes());

    let mut offset = (6 + frames.len() * 16) as u32;
    for (sz, data) in &frames {
        let dim_byte = if *sz >= 256 { 0u8 } else { *sz as u8 };
        ico.push(dim_byte); // width
        ico.push(dim_byte); // height
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bit count
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &frames {
        ico.extend_from_slice(data);
    }

    std::fs::write(assets_dir.join("mica.ico"), &ico).map_err(|e| e.to_string())?;
    Ok(())
}

#[allow(dead_code)]
fn encode_png_rgba(size: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::RgbaImage::from_raw(size, size, rgba.to_vec())
        .ok_or_else(|| "Invalid RGBA buffer dimensions".to_string())?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    img.write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(cursor.into_inner())
}
