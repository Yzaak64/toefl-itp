//! Dibuja la interfaz con la CPU. Evita cargar OpenGL/Vulkan, que por sí solos
//! ocupan más memoria que toda la aplicación.
use egui::epaint::{ClippedPrimitive, Primitive, Vertex, textures::TexturesDelta};
use egui::{Color32, ImageData, TextureId};
use std::collections::HashMap;

struct Tex {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

#[derive(Default)]
pub struct Raster {
    tex: HashMap<TextureId, Tex>,
}

impl Raster {
    pub fn set_textures(&mut self, delta: &TexturesDelta) {
        for (id, d) in delta.set.iter().flat_map(|(id, ds)| ds.iter().map(move |d| (id, d))) {
            let ImageData::Color(img) = &d.image;
            let [w, h] = img.resolution();
            match d.pos {
                None => {
                    self.tex.insert(*id, Tex { w, h, px: img.pixels().to_vec() });
                }
                Some([x, y]) => {
                    if let Some(t) = self.tex.get_mut(id) {
                        for row in 0..h {
                            let dst = (y + row) * t.w + x;
                            t.px[dst..dst + w].copy_from_slice(&img.pixels()[row * w..(row + 1) * w]);
                        }
                    }
                }
            }
        }
    }

    pub fn free_textures(&mut self, delta: &TexturesDelta) {
        for id in &delta.free {
            self.tex.remove(id);
        }
    }

    pub fn paint(&self, buf: &mut [u32], w: usize, h: usize, ppp: f32, prims: &[ClippedPrimitive]) {
        for p in prims {
            let r = p.clip_rect;
            let clip = Clip {
                x0: ((r.min.x * ppp).round().max(0.0) as usize).min(w),
                y0: ((r.min.y * ppp).round().max(0.0) as usize).min(h),
                x1: ((r.max.x * ppp).round().max(0.0) as usize).min(w),
                y1: ((r.max.y * ppp).round().max(0.0) as usize).min(h),
            };
            if clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
                continue;
            }
            let Primitive::Mesh(mesh) = &p.primitive else { continue };
            let Some(tex) = self.tex.get(&mesh.texture_id) else { continue };
            for t in mesh.indices.chunks_exact(3) {
                let v = [
                    &mesh.vertices[t[0] as usize],
                    &mesh.vertices[t[1] as usize],
                    &mesh.vertices[t[2] as usize],
                ];
                triangle(buf, w, &clip, ppp, v, tex);
            }
        }
    }
}

struct Clip {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

#[inline(always)]
fn blend(dst: &mut u32, r: u32, g: u32, b: u32, a: u32) {
    if a == 0 && (r | g | b) == 0 {
        return;
    }
    let inv = 255 - a;
    let d = *dst;
    let f = |s: u32, d: u32| (s + (d * inv + 127) / 255).min(255);
    *dst = (f(r, (d >> 16) & 255) << 16) | (f(g, (d >> 8) & 255) << 8) | f(b, d & 255);
}

#[inline(always)]
fn mul(a: u32, b: u32) -> u32 {
    (a * b + 127) / 255
}

fn triangle(buf: &mut [u32], w: usize, clip: &Clip, ppp: f32, v: [&Vertex; 3], tex: &Tex) {
    let p = [
        (v[0].pos.x * ppp, v[0].pos.y * ppp),
        (v[1].pos.x * ppp, v[1].pos.y * ppp),
        (v[2].pos.x * ppp, v[2].pos.y * ppp),
    ];
    let min_y = p[0].1.min(p[1].1).min(p[2].1);
    let max_y = p[0].1.max(p[1].1).max(p[2].1);
    let min_x = p[0].0.min(p[1].0).min(p[2].0);
    let max_x = p[0].0.max(p[1].0).max(p[2].0);
    if max_x <= clip.x0 as f32 || min_x >= clip.x1 as f32 || !(max_y > min_y) {
        return;
    }
    let y0 = ((min_y - 0.5).ceil().max(clip.y0 as f32)) as usize;
    let y1 = ((max_y - 0.5).ceil().clamp(0.0, clip.y1 as f32)) as usize;
    if y0 >= y1 {
        return;
    }
    let det = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
    if det.abs() < 1e-6 {
        return;
    }
    // Plano afín de un atributo: valor en p0, derivada en x, derivada en y.
    let plane = |a: f32, b: f32, c: f32| {
        let dx = ((b - a) * (p[2].1 - p[0].1) - (c - a) * (p[1].1 - p[0].1)) / det;
        let dy = ((c - a) * (p[1].0 - p[0].0) - (b - a) * (p[2].0 - p[0].0)) / det;
        (a, dx, dy)
    };
    let flat_color = v[0].color == v[1].color && v[1].color == v[2].color;
    let flat_uv = v[0].uv == v[1].uv && v[1].uv == v[2].uv;
    let (tw, th) = (tex.w as f32, tex.h as f32);
    let sample = |u: f32, t: f32| -> Color32 {
        let x = (u.max(0.0) as usize).min(tex.w - 1);
        let y = (t.max(0.0) as usize).min(tex.h - 1);
        tex.px[y * tex.w + x]
    };
    let flat_texel = flat_uv.then(|| sample(v[0].uv.x * tw, v[0].uv.y * th));
    let up = plane(v[0].uv.x * tw, v[1].uv.x * tw, v[2].uv.x * tw);
    let vp = plane(v[0].uv.y * th, v[1].uv.y * th, v[2].uv.y * th);
    let c: [[f32; 4]; 3] = [0, 1, 2].map(|i| v[i].color.to_array().map(|x| x as f32));
    let cp = [0, 1, 2, 3].map(|i| plane(c[0][i], c[1][i], c[2][i]));

    let edges = [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])];
    for y in y0..y1 {
        let yc = y as f32 + 0.5;
        let (mut xl, mut xr) = (f32::MAX, f32::MIN);
        for (a, b) in edges {
            // Orden canónico: dos triángulos vecinos calculan el mismo borde.
            let (a, b) = if (a.1, a.0) <= (b.1, b.0) { (a, b) } else { (b, a) };
            if a.1 <= yc && yc < b.1 {
                let x = a.0 + (yc - a.1) * (b.0 - a.0) / (b.1 - a.1);
                xl = xl.min(x);
                xr = xr.max(x);
            }
        }
        if xl >= xr {
            continue;
        }
        let x0 = ((xl - 0.5).ceil().max(clip.x0 as f32)) as usize;
        let x1 = ((xr - 0.5).ceil().clamp(0.0, clip.x1 as f32)) as usize;
        if x0 >= x1 {
            continue;
        }
        let row = &mut buf[y * w + x0..y * w + x1];
        let (ox, oy) = (x0 as f32 + 0.5 - p[0].0, yc - p[0].1);
        let at = |pl: (f32, f32, f32)| pl.0 + pl.1 * ox + pl.2 * oy;

        if flat_color {
            let [cr, cg, cb, ca] = v[0].color.to_array().map(|x| x as u32);
            if let Some(t) = flat_texel {
                let [tr, tg, tb, ta] = t.to_array().map(|x| x as u32);
                let (r, g, b, a) = (mul(cr, tr), mul(cg, tg), mul(cb, tb), mul(ca, ta));
                if a == 255 {
                    row.fill((r << 16) | (g << 8) | b);
                } else {
                    for d in row {
                        blend(d, r, g, b, a);
                    }
                }
            } else {
                let (mut u, mut t) = (at(up), at(vp));
                for d in row {
                    let [tr, tg, tb, ta] = sample(u, t).to_array().map(|x| x as u32);
                    if ta != 0 {
                        blend(d, mul(cr, tr), mul(cg, tg), mul(cb, tb), mul(ca, ta));
                    }
                    u += up.1;
                    t += vp.1;
                }
            }
        } else {
            let mut col = cp.map(at);
            let (mut u, mut t) = (at(up), at(vp));
            for d in row {
                let tx = flat_texel.unwrap_or_else(|| sample(u, t));
                let [tr, tg, tb, ta] = tx.to_array().map(|x| x as u32);
                let k = col.map(|x| (x + 0.5).clamp(0.0, 255.0) as u32);
                blend(d, mul(k[0], tr), mul(k[1], tg), mul(k[2], tb), mul(k[3], ta));
                for i in 0..4 {
                    col[i] += cp[i].1;
                }
                u += up.1;
                t += vp.1;
            }
        }
    }
}
