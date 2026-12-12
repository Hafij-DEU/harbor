//! Lumina Blush wallpaper: a soft blush backdrop with a fan of shaded petals
//! growing from the bottom-right corner. Rendered on the CPU with tiny-skia
//! (light and dark variants) and saved under ~/.local/share/backgrounds.

use tiny_skia::*;

const DESIGN_W: f32 = 2000.0;
const DESIGN_H: f32 = 1250.0;

#[derive(Clone, Copy)]
struct C(u32, f32);

impl C {
    fn skia(self) -> Color {
        Color::from_rgba8(
            (self.0 >> 16) as u8,
            (self.0 >> 8) as u8,
            self.0 as u8,
            (self.1 * 255.0).round() as u8,
        )
    }
    fn with(self, a: f32) -> Color {
        C(self.0, self.1 * a).skia()
    }
}

struct Look {
    bg: (C, C),
    glow: C,
    /// (base colour, tip colour) for each blade, back to front.
    blades: [(C, C); 8],
    blade_alpha: (f32, f32),
    rim: C,
    shadow: C,
    light: C,
    dark: C,
    grain: f32,
}

fn look(dark: bool) -> Look {
    let blades = [
        (C(0xD94468, 1.0), C(0xF07F98, 1.0)),
        (C(0xF3C7D1, 1.0), C(0xFDF2F4, 1.0)),
        (C(0xD7C6E3, 1.0), C(0xF1EAF6, 1.0)),
        (C(0xF0C1A9, 1.0), C(0xFBE7DB, 1.0)),
        (C(0xEA8FA4, 1.0), C(0xF8D3DC, 1.0)),
        (C(0xDE5476, 1.0), C(0xF3A9BA, 1.0)),
        (C(0xEFAFBE, 1.0), C(0xFADCE3, 1.0)),
        (C(0xF2C6AE, 1.0), C(0xFCEADF, 1.0)),
    ];
    if dark {
        Look {
            bg: (C(0x1C1320, 1.0), C(0x2C1828, 1.0)),
            glow: C(0x7A2A4A, 0.45),
            blades,
            blade_alpha: (0.70, 0.30),
            rim: C(0xFFFFFF, 0.30),
            shadow: C(0x000000, 0.40),
            light: C(0xFFFFFF, 0.22),
            dark: C(0x000000, 0.35),
            grain: 3.0,
        }
    } else {
        Look {
            bg: (C(0xFCF1F3, 1.0), C(0xF8DCE3, 1.0)),
            glow: C(0xF6C3CF, 0.55),
            blades,
            blade_alpha: (0.93, 0.93),
            rim: C(0xFFFFFF, 0.85),
            shadow: C(0x8A3A50, 0.16),
            light: C(0xFFFFFF, 0.42),
            dark: C(0x9A2E52, 0.11),
            grain: 3.0,
        }
    }
}

/// (tip, half width, bend) in the 2000 x 1250 design space; all share one base.
const BASE: (f32, f32) = (2250.0, 1420.0);
const FAN: [((f32, f32), f32, f32); 8] = [
    ((830.0, 418.0), 0.055, 0.04),
    ((1065.0, 258.0), 0.060, 0.05),
    ((1405.0, 272.0), 0.070, 0.03),
    ((1655.0, 278.0), 0.065, 0.02),
    ((1885.0, 342.0), 0.060, 0.01),
    ((1240.0, 640.0), 0.075, -0.02),
    ((1180.0, 905.0), 0.060, -0.04),
    ((1020.0, 1032.0), 0.050, -0.05),
];

fn box_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let idx = |line: usize, i: usize| {
        if horizontal {
            (line * w + i) * 4
        } else {
            (i * w + line) * 4
        }
    };
    let div = (2 * r + 1) as u32;
    for line in 0..lines {
        let mut sum = [0u32; 4];
        for k in 0..=2 * r {
            let i = (k as isize - r as isize).clamp(0, len as isize - 1) as usize;
            let p = idx(line, i);
            for c in 0..4 {
                sum[c] += src[p + c] as u32;
            }
        }
        for i in 0..len {
            let p = idx(line, i);
            for c in 0..4 {
                dst[p + c] = ((sum[c] + div / 2) / div) as u8;
            }
            let out = idx(line, (i as isize - r as isize).max(0) as usize);
            let inn = idx(line, (i + r + 1).min(len - 1));
            for c in 0..4 {
                sum[c] = sum[c] + src[inn + c] as u32 - src[out + c] as u32;
            }
        }
    }
}

/// Three box passes each way, close to a gaussian.
fn blur(p: &mut Pixmap, radius: f32) {
    let r = (radius / 1.7).round().max(1.0) as usize;
    let (w, h) = (p.width() as usize, p.height() as usize);
    let mut tmp = vec![0u8; w * h * 4];
    for _ in 0..3 {
        box_pass(p.data(), &mut tmp, w, h, r, true);
        box_pass(&tmp, p.data_mut(), w, h, r, false);
    }
}

fn solid(c: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(c);
    paint.anti_alias = true;
    paint
}

fn shadow(canvas: &mut Pixmap, path: &Path, color: Color, blur_px: f32, dy: f32) {
    let pad = (blur_px * 2.0).ceil() + 2.0;
    let b = path.bounds();
    let (x0, y0) = ((b.left() - pad).floor(), (b.top() - pad + dy).floor());
    let (lw, lh) = (
        (b.width() + 2.0 * pad).ceil() as u32,
        (b.height() + 2.0 * pad).ceil() as u32,
    );
    let Some(mut layer) = Pixmap::new(lw, lh) else {
        return;
    };
    layer.fill_path(
        path,
        &solid(color),
        FillRule::Winding,
        Transform::from_translate(-x0, -y0 + dy),
        None,
    );
    blur(&mut layer, blur_px);
    canvas.draw_pixmap(
        x0 as i32,
        y0 as i32,
        layer.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

fn gradient(a: (f32, f32), b: (f32, f32), stops: Vec<GradientStop>) -> Option<Shader<'static>> {
    LinearGradient::new(
        Point::from_xy(a.0, a.1),
        Point::from_xy(b.0, b.1),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    )
}

/// Renders the wallpaper; `None` only for an impossible size.
#[allow(dead_code)] // kept for the tests and callers wanting plain Blush
pub fn render_petals(w: u32, h: u32, dark: bool) -> Option<Pixmap> {
    render_petals_hue(w, h, dark, 0.0)
}

/// Blush's rose hue; the accent version turns every colour by the
/// difference, so the shading stays the same in any accent.
const ROSE_HUE: f32 = 345.0;

/// Turns a colour's hue by `deg`, keeping lightness and saturation.
fn turn(c: C, deg: f32) -> C {
    if deg == 0.0 {
        return c;
    }
    let (r, g, b) = (
        ((c.0 >> 16) & 255) as f32 / 255.0,
        ((c.0 >> 8) & 255) as f32 / 255.0,
        (c.0 & 255) as f32 / 255.0,
    );
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    let d = mx - mn;
    if d < 1e-4 {
        return c;
    }
    let sat = d / (1.0 - (2.0 * l - 1.0).abs());
    let mut h = if mx == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    h = (h + deg).rem_euclid(360.0);
    let cc = (1.0 - (2.0 * l - 1.0).abs()) * sat;
    let x = cc * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - cc / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (cc, x, 0.0),
        1 => (x, cc, 0.0),
        2 => (0.0, cc, x),
        3 => (0.0, x, cc),
        4 => (x, 0.0, cc),
        _ => (cc, 0.0, x),
    };
    let to = |v: f32| (((v + m) * 255.0).round().clamp(0.0, 255.0)) as u32;
    C((to(r) << 16) | (to(g) << 8) | to(b), c.1)
}

/// Hue of an RGB colour in degrees.
pub fn hue_of(rgb: [u8; 3]) -> f32 {
    let (r, g, b) = (rgb[0] as f32, rgb[1] as f32, rgb[2] as f32);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx - mn < 1.0 {
        return ROSE_HUE;
    }
    let d = mx - mn;
    if mx == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if mx == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    }
}

/// The wallpaper with its colours turned toward the accent hue `hue`
/// (0 = the original Blush colours).
pub fn render_petals_hue(w: u32, h: u32, dark: bool, hue: f32) -> Option<Pixmap> {
    let deg = if hue == 0.0 { 0.0 } else { hue - ROSE_HUE };
    let mut l = look(dark);
    l.bg = (turn(l.bg.0, deg), turn(l.bg.1, deg));
    l.glow = turn(l.glow, deg);
    l.shadow = turn(l.shadow, deg);
    l.dark = turn(l.dark, deg);
    for b in l.blades.iter_mut() {
        *b = (turn(b.0, deg), turn(b.1, deg));
    }
    let l = l;
    let (wf, hf) = (w as f32, h as f32);
    let s = (wf / DESIGN_W).max(hf / DESIGN_H);
    let mut c = Pixmap::new(w, h)?;
    let full = Rect::from_xywh(0.0, 0.0, wf, hf)?;
    let bg = gradient(
        (0.0, 0.0),
        (wf, hf),
        vec![
            GradientStop::new(0.0, l.bg.0.skia()),
            GradientStop::new(1.0, l.bg.1.skia()),
        ],
    )?;
    c.fill_rect(
        full,
        &Paint {
            shader: bg,
            anti_alias: true,
            ..Default::default()
        },
        Transform::identity(),
        None,
    );
    if let Some(glow) = RadialGradient::new(
        Point::from_xy(1450.0 * s, 760.0 * s),
        Point::from_xy(1450.0 * s, 760.0 * s),
        0.42 * wf,
        vec![
            GradientStop::new(0.0, l.glow.skia()),
            GradientStop::new(1.0, l.glow.with(0.0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        c.fill_rect(
            full,
            &Paint {
                shader: glow,
                anti_alias: true,
                ..Default::default()
            },
            Transform::identity(),
            None,
        );
    }

    let rim = Stroke {
        width: (1.6 * wf / DESIGN_W).max(1.0),
        ..Default::default()
    };
    let (bx, by) = (BASE.0 * s, BASE.1 * s);
    for (i, &((tx, ty), width, bend)) in FAN.iter().enumerate() {
        let (tx, ty) = (tx * s, ty * s);
        let (dx, dy) = (tx - bx, ty - by);
        let len = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = (-dy / len, dx / len);
        let (wd, bd) = (width * len, bend * len);
        let at = |t: f32, off: f32| (bx + dx * t + nx * off, by + dy * t + ny * off);
        let (l1, l2) = (at(0.35, wd + bd), at(0.75, wd * 0.85 + bd));
        let (r1, r2) = (at(0.75, -wd * 0.55 + bd), at(0.35, -wd * 0.9 + bd));
        let mut pb = PathBuilder::new();
        pb.move_to(bx, by);
        pb.cubic_to(l1.0, l1.1, l2.0, l2.1, tx, ty);
        pb.cubic_to(r1.0, r1.1, r2.0, r2.1, bx, by);
        pb.close();
        let path = pb.finish()?;

        // Soft ambient shadow, then a tight contact shadow.
        shadow(&mut c, &path, l.shadow.skia(), 0.010 * wf, 0.006 * wf);
        shadow(&mut c, &path, l.shadow.with(0.9), 0.0025 * wf, 0.0018 * wf);
        let (base, tip) = l.blades[i];
        if let Some(body) = gradient(
            (bx, by),
            (tx, ty),
            vec![
                GradientStop::new(0.0, base.with(l.blade_alpha.0)),
                GradientStop::new(1.0, tip.with(l.blade_alpha.1)),
            ],
        ) {
            c.fill_path(
                &path,
                &Paint {
                    shader: body,
                    anti_alias: true,
                    ..Default::default()
                },
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        // Side light: lit edge, soft fold, shaded edge.
        let (mx, my) = (bx + dx * 0.55 + nx * bd, by + dy * 0.55 + ny * bd);
        if let Some(light) = gradient(
            (mx + nx * wd, my + ny * wd),
            (mx - nx * wd * 0.75, my - ny * wd * 0.75),
            vec![
                GradientStop::new(0.0, l.light.with(1.0)),
                GradientStop::new(0.30, l.light.with(0.35)),
                GradientStop::new(0.52, l.light.with(0.0)),
                GradientStop::new(0.58, l.dark.with(0.55)),
                GradientStop::new(1.0, l.dark.with(1.0)),
            ],
        ) {
            c.fill_path(
                &path,
                &Paint {
                    shader: light,
                    anti_alias: true,
                    ..Default::default()
                },
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        c.stroke_path(
            &path,
            &solid(l.rim.skia()),
            &rim,
            Transform::identity(),
            None,
        );
    }

    // Grain hides banding in the soft gradients.
    let cw = w as usize;
    for (i, px) in c.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % cw) as u32, (i / cw) as u32);
        let mut n = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77);
        n ^= n >> 15;
        n = n.wrapping_mul(0x2C1B_3C6D);
        n ^= n >> 12;
        let d = ((n & 0xFF) as f32 / 255.0 - 0.5) * 2.0 * l.grain;
        let a = px[3] as f32;
        for ch in &mut px[..3] {
            *ch = (*ch as f32 + d).clamp(0.0, a).round() as u8;
        }
    }
    Some(c)
}

/// Renders both variants into ~/.local/share/backgrounds and returns
/// (light path, dark path).
pub fn write_petal_wallpapers(w: u32, h: u32) -> Result<(String, String), String> {
    // colours follow the GNOME accent; the name changes with it so GNOME reloads
    let accent = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "accent-color"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().trim_matches('\'').to_owned())
        .unwrap_or_default();
    let hue = if accent.is_empty() { 0.0 } else { hue_of(crate::theme::gnome_accent(&accent)) };
    let tag = if accent.is_empty() { "blush".to_owned() } else { accent.clone() };
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_owned())?;
    let dir = format!("{home}/.local/share/backgrounds");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {dir}: {e}"))?;
    let mut out = Vec::new();
    for (dark, suffix) in [(false, ""), (true, "-dark")] {
        let path = format!("{dir}/lumina-{tag}{suffix}.png");
        let tmp = format!("{path}.tmp");
        let pix = render_petals_hue(w, h, dark, hue).ok_or("Could not draw the wallpaper")?;
        pix.save_png(&tmp)
            .map_err(|e| format!("Could not save {path}: {e}"))?;
        std::fs::rename(&tmp, &path).map_err(|e| format!("Could not save {path}: {e}"))?;
        out.push(path);
    }
    Ok((out.remove(0), out.remove(0)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn accent_previews() {
        let out = std::env::var("PETAL_PREVIEW").unwrap_or_default();
        if out.is_empty() { return; }
        for (n, rgb) in [("teal", [0x21u8, 0x90, 0xa4]), ("purple", [0x91, 0x41, 0xac])] {
            for d in [false, true] {
                let p = super::render_petals_hue(1000, 625, d, super::hue_of(rgb)).unwrap();
                p.save_png(format!("{out}/{n}{}.png", if d { "-dark" } else { "" })).unwrap();
            }
        }
    }

    use super::*;

    #[test]
    fn renders_both_variants() {
        for dark in [false, true] {
            let p = render_petals(320, 200, dark).expect("pixmap");
            // Corner pixel is backdrop, fully opaque.
            assert_eq!(p.pixel(0, 0).unwrap().alpha(), 255);
            // Bottom-right is covered by petals, so it differs from the top-left.
            assert_ne!(p.pixel(0, 0), p.pixel(310, 190));
        }
    }
}
