//! Test-only software renderer: a frame's tessellated egui output → pixels → PNG, so the
//! whole-app visual checks can save a screenshot without a window or a GPU.

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::epaint::{ClippedPrimitive, ImageData, Primitive};
use eframe::egui::{self, Color32, TextureId};

/// The textures egui has handed out so far (the font atlas, mostly).
#[derive(Default)]
pub struct Textures(HashMap<TextureId, (usize, usize, Vec<Color32>)>);

impl Textures {
    /// Apply one frame's texture updates (call for every frame, in order).
    pub fn apply(&mut self, delta: &egui::TexturesDelta) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                let ImageData::Color(img) = &d.image;
                let [w, h] = img.resolution();
                match d.pos {
                    None => {
                        self.0.insert(*id, (w, h, img.pixels().to_vec()));
                    }
                    Some([x0, y0]) => {
                        if let Some((tw, _, px)) = self.0.get_mut(id) {
                            for y in 0..h {
                                for x in 0..w {
                                    px[(y0 + y) * *tw + x0 + x] = img.pixels()[y * w + x];
                                }
                            }
                        }
                    }
                }
            }
        }
        for id in &delta.free {
            self.0.remove(id);
        }
    }

    fn sample(&self, id: TextureId, uv: egui::Pos2) -> Color32 {
        let Some((w, h, px)) = self.0.get(&id) else {
            return Color32::WHITE;
        };
        let x = ((uv.x * *w as f32) as usize).min(w - 1);
        let y = ((uv.y * *h as f32) as usize).min(h - 1);
        px[y * w + x]
    }
}

fn edge(a: egui::Pos2, b: egui::Pos2, p: egui::Pos2) -> f32 {
    (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
}

/// Rasterize `prims` (points, at `ppp`) into a `w`×`h` pixel image over `clear`.
pub fn render(
    prims: &[ClippedPrimitive],
    tex: &Textures,
    ppp: f32,
    (w, h): (usize, usize),
    clear: Color32,
) -> Vec<[f32; 4]> {
    let c = clear.to_array().map(f32::from);
    let mut img = vec![c; w * h];
    for prim in prims {
        let Primitive::Mesh(mesh) = &prim.primitive else {
            continue;
        };
        let clip = prim.clip_rect;
        let (cx0, cy0) = ((clip.min.x * ppp).max(0.0), (clip.min.y * ppp).max(0.0));
        let (cx1, cy1) = (
            (clip.max.x * ppp).min(w as f32),
            (clip.max.y * ppp).min(h as f32),
        );
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|k| mesh.vertices[tri[k] as usize]);
            let p = v.map(|v| egui::pos2(v.pos.x * ppp, v.pos.y * ppp));
            let area = edge(p[0], p[1], p[2]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = p
                .iter()
                .map(|p| p.x)
                .fold(f32::MAX, f32::min)
                .max(cx0)
                .floor() as usize;
            let y0 = p
                .iter()
                .map(|p| p.y)
                .fold(f32::MAX, f32::min)
                .max(cy0)
                .floor() as usize;
            let x1 = p
                .iter()
                .map(|p| p.x)
                .fold(f32::MIN, f32::max)
                .min(cx1)
                .ceil() as usize;
            let y1 = p
                .iter()
                .map(|p| p.y)
                .fold(f32::MIN, f32::max)
                .min(cy1)
                .ceil() as usize;
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let pc = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if pc.x < cx0 || pc.x >= cx1 || pc.y < cy0 || pc.y >= cy1 {
                        continue;
                    }
                    let b0 = edge(p[1], p[2], pc) / area;
                    let b1 = edge(p[2], p[0], pc) / area;
                    let b2 = 1.0 - b0 - b1;
                    if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                        continue;
                    }
                    let uv = egui::pos2(
                        b0 * v[0].uv.x + b1 * v[1].uv.x + b2 * v[2].uv.x,
                        b0 * v[0].uv.y + b1 * v[1].uv.y + b2 * v[2].uv.y,
                    );
                    let t = tex.sample(mesh.texture_id, uv).to_array().map(f32::from);
                    let col = [0, 1, 2].map(|k| v[k].color.to_array().map(f32::from));
                    let mut src = [0.0f32; 4];
                    for (i, s) in src.iter_mut().enumerate() {
                        let vc = b0 * col[0][i] + b1 * col[1][i] + b2 * col[2][i];
                        *s = vc * t[i] / 255.0;
                    }
                    let dst = &mut img[y * w + x];
                    let keep = 1.0 - src[3] / 255.0;
                    for i in 0..4 {
                        dst[i] = src[i] + dst[i] * keep;
                    }
                }
            }
        }
    }
    img
}

/// Write `img` (premultiplied, composited over an opaque colour) as an RGB PNG.
pub fn save_png(path: &Path, img: &[[f32; 4]], (w, h): (usize, usize)) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(std::io::Error::other)?;
    let data: Vec<u8> = img
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]].map(|c| c.round().clamp(0.0, 255.0) as u8))
        .collect();
    writer
        .write_image_data(&data)
        .map_err(std::io::Error::other)
}
