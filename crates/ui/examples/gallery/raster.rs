//! A tiny software renderer for headless egui output (std only): replays texture deltas,
//! rasterises tessellated meshes with premultiplied-alpha blending and writes an RGB PNG
//! (stored deflate). Good enough to screenshot the component sheet without a GPU.

use std::collections::HashMap;

use egui::epaint::textures::TexturesDelta;
use egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId, Vertex};
use egui::Color32;

/// Premultiplied RGBA in 0..=1.
type Px = [f32; 4];

fn px(c: Color32) -> Px {
    let [r, g, b, a] = c.to_array();
    [r, g, b, a].map(|v| f32::from(v) / 255.0)
}

struct Image {
    size: [usize; 2],
    texels: Vec<Px>,
}

impl Image {
    fn sample(&self, u: f32, v: f32) -> Px {
        let [w, h] = self.size;
        let x = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
        let y = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let t = |x, y| self.texels[y * w + x];
        let mut out = [0.0; 4];
        for (i, o) in out.iter_mut().enumerate() {
            let top = t(x0, y0)[i] * (1.0 - fx) + t(x1, y0)[i] * fx;
            let bottom = t(x0, y1)[i] * (1.0 - fx) + t(x1, y1)[i] * fx;
            *o = top * (1.0 - fy) + bottom * fy;
        }
        out
    }
}

/// Every texture egui has uploaded so far.
#[derive(Default)]
pub struct Textures(HashMap<TextureId, Image>);

impl Textures {
    pub fn apply(&mut self, delta: &TexturesDelta) {
        for (id, deltas) in &delta.set {
            for d in deltas {
                let ImageData::Color(image) = &d.image;
                let texels: Vec<Px> = image.pixels().iter().copied().map(px).collect();
                let [w, h] = image.resolution();
                match d.pos {
                    None => {
                        self.0.insert(
                            *id,
                            Image {
                                size: [w, h],
                                texels,
                            },
                        );
                    }
                    Some([x0, y0]) => {
                        let target = self.0.get_mut(id).expect("patch of an unknown texture");
                        for y in 0..h {
                            for x in 0..w {
                                target.texels[(y0 + y) * target.size[0] + x0 + x] =
                                    texels[y * w + x];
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
}

fn edge(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// Pixels exactly on a shared edge belong to one of its two triangles only.
fn owns_ties(a: [f32; 2], b: [f32; 2]) -> bool {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    dy > 0.0 || (dy == 0.0 && dx < 0.0)
}

/// Rasterise `primitives` at `ppp` onto a `size` framebuffer cleared to `clear`.
pub fn render(
    primitives: &[ClippedPrimitive],
    textures: &Textures,
    size: [usize; 2],
    ppp: f32,
    clear: Color32,
) -> Vec<Px> {
    let [w, h] = size;
    let mut fb = vec![px(clear); w * h];
    for prim in primitives {
        let Primitive::Mesh(mesh) = &prim.primitive else {
            continue;
        };
        let Some(tex) = textures.0.get(&mesh.texture_id) else {
            continue;
        };
        let clip = prim.clip_rect;
        let cx0 = ((clip.min.x * ppp).round().max(0.0) as usize).min(w);
        let cy0 = ((clip.min.y * ppp).round().max(0.0) as usize).min(h);
        let cx1 = ((clip.max.x * ppp).round().max(0.0) as usize).min(w);
        let cy1 = ((clip.max.y * ppp).round().max(0.0) as usize).min(h);
        for tri in mesh.indices.as_chunks::<3>().0 {
            let mut v: [Vertex; 3] = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
            let pos = |v: &Vertex| [v.pos.x * ppp, v.pos.y * ppp];
            let mut area = edge(pos(&v[0]), pos(&v[1]), pos(&v[2]));
            if area == 0.0 {
                continue;
            }
            if area < 0.0 {
                v.swap(1, 2);
                area = -area;
            }
            let [p0, p1, p2] = [pos(&v[0]), pos(&v[1]), pos(&v[2])];
            let min_x = p0[0].min(p1[0]).min(p2[0]).floor().max(cx0 as f32) as usize;
            let max_x = (p0[0].max(p1[0]).max(p2[0]).ceil() as usize).min(cx1);
            let min_y = p0[1].min(p1[1]).min(p2[1]).floor().max(cy0 as f32) as usize;
            let max_y = (p0[1].max(p1[1]).max(p2[1]).ceil() as usize).min(cy1);
            let colors = [px(v[0].color), px(v[1].color), px(v[2].color)];
            let uvs = [v[0].uv, v[1].uv, v[2].uv];
            let edges = [(p1, p2), (p2, p0), (p0, p1)];
            for y in min_y..max_y {
                for x in min_x..max_x {
                    let p = [x as f32 + 0.5, y as f32 + 0.5];
                    let mut wts = [0.0; 3];
                    let mut inside = true;
                    for (i, (a, b)) in edges.iter().enumerate() {
                        let e = edge(*a, *b, p);
                        if e < 0.0 || (e == 0.0 && !owns_ties(*a, *b)) {
                            inside = false;
                            break;
                        }
                        wts[i] = e / area;
                    }
                    if !inside {
                        continue;
                    }
                    let u = wts[0] * uvs[0].x + wts[1] * uvs[1].x + wts[2] * uvs[2].x;
                    let t = wts[0] * uvs[0].y + wts[1] * uvs[1].y + wts[2] * uvs[2].y;
                    let texel = tex.sample(u, t);
                    let dst = &mut fb[y * w + x];
                    let mut src = [0.0; 4];
                    for (i, s) in src.iter_mut().enumerate() {
                        let c =
                            wts[0] * colors[0][i] + wts[1] * colors[1][i] + wts[2] * colors[2][i];
                        *s = c * texel[i];
                    }
                    for i in 0..4 {
                        dst[i] = src[i] + dst[i] * (1.0 - src[3]);
                    }
                }
            }
        }
    }
    fb
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffff_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in bytes {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// An 8-bit RGB PNG of `fb` (opaque), deflate-stored.
pub fn png(fb: &[Px], size: [usize; 2]) -> Vec<u8> {
    let [w, h] = size;
    let mut raw = Vec::with_capacity((w * 3 + 1) * h);
    for row in fb.chunks_exact(w) {
        raw.push(0); // filter: none
        for p in row {
            raw.extend(
                p[..3]
                    .iter()
                    .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8),
            );
        }
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_and_adler_known_values() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
    }
}
