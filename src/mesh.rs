//! Bo'lak (16x16x16) meshi: faqat havoga ochiq yuzlar chiziladi (yer ostidagi yopiq yuzlar yo'q), burchaklarda AO.
use crate::blocks::*;
use crate::noise::{hash3, unit};
use crate::world::{chunk_origin, World, CP};

/// Cho'qqi: joy (f32x3), rang+AO (u8x4), normal+yorug'lik bayrog'i (i8x4). Jami 20 bayt.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub p: [f32; 3],
    pub c: [u8; 4],
    pub n: [i8; 4],
}

/// Bitta meshdagi cho'qqilar chegarasi (u16 indeks): to'rtburchak soni 16383 dan oshmasin.
pub const MAX_VERTS: usize = 65532;

#[derive(Default)]
pub struct MeshData {
    pub opaque: Vec<Vec<Vertex>>,
    pub water: Vec<Vec<Vertex>>,
}

impl MeshData {
    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.water.is_empty()
    }
    pub fn quads(&self) -> usize {
        self.opaque.iter().chain(self.water.iter()).map(|v| v.len() / 4).sum()
    }
}

pub fn push_quad(parts: &mut Vec<Vec<Vertex>>, q: [Vertex; 4]) {
    if parts.last().map_or(true, |p| p.len() + 4 > MAX_VERTS) {
        parts.push(Vec::with_capacity(4096));
    }
    parts.last_mut().unwrap().extend_from_slice(&q);
}

pub fn vtx(p: [f32; 3], col: [f32; 3], ao: f32, n: [f32; 3], emis: bool) -> Vertex {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let s = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
    Vertex {
        p,
        c: [q(col[0]), q(col[1]), q(col[2]), q(ao)],
        n: [s(n[0]), s(n[1]), s(n[2]), if emis { 127 } else { 0 }],
    }
}

const AO_LEVEL: [f32; 4] = [0.50, 0.68, 0.84, 1.0];

/// Bo'lakni mesh qiladi. Qo'shni bo'laklar kerak bo'lsa avtomatik hosil qilinadi.
pub fn mesh_chunk(world: &World, cp: CP) -> MeshData {
    let p = world.padded(cp);
    let mut out = MeshData::default();
    // Ichki qismi bo'shmi?
    let mut any = false;
    'scan: for y in 0..16usize {
        for z in 0..16usize {
            for x in 0..16usize {
                if p[(x + 1) + (z + 1) * 18 + (y + 1) * 324] != AIR {
                    any = true;
                    break 'scan;
                }
            }
        }
    }
    if !any {
        return out;
    }
    let at = |x: i32, y: i32, z: i32| -> u8 { p[(x + 1) as usize + (z + 1) as usize * 18 + (y + 1) as usize * 324] };
    let o = chunk_origin(cp);
    for y in 0..16i32 {
        for z in 0..16i32 {
            for x in 0..16i32 {
                let b = at(x, y, z);
                if b == AIR {
                    continue;
                }
                let pos = [x, y, z];
                for face in 0..6usize {
                    let axis = face / 2;
                    let sign: i32 = if face % 2 == 0 { 1 } else { -1 };
                    let mut d = [0i32; 3];
                    d[axis] = sign;
                    let nb = at(x + d[0], y + d[1], z + d[2]);
                    let visible = if b == WATER { nb == AIR } else { nb == AIR || nb == WATER };
                    if !visible {
                        continue;
                    }
                    let (ua, va) = ((axis + 1) % 3, (axis + 2) % 3);
                    let kind = if axis == 1 {
                        if sign > 0 {
                            0
                        } else {
                            2
                        }
                    } else {
                        1
                    };
                    let mut nrm = [0.0f32; 3];
                    nrm[axis] = sign as f32;
                    let emis = emissive(b);
                    let var = 0.92
                        + 0.16 * unit(hash3(7, o.0 + x as i64, o.1 + y as i64, o.2 + z as i64));
                    let col = {
                        let c = color(b, kind);
                        if emis {
                            [c[0], c[1], c[2]]
                        } else {
                            [c[0] * var, c[1] * var, c[2] * var]
                        }
                    };
                    // AO
                    let a = [x + d[0], y + d[1], z + d[2]];
                    let mut ao = [3usize; 4];
                    if b != WATER && !emis {
                        for (ci, (cu, cv)) in [(0, 0), (1, 0), (1, 1), (0, 1)].iter().enumerate() {
                            let du = *cu * 2 - 1;
                            let dv = *cv * 2 - 1;
                            let mut s1p = a;
                            s1p[ua] += du;
                            let mut s2p = a;
                            s2p[va] += dv;
                            let mut cp2 = a;
                            cp2[ua] += du;
                            cp2[va] += dv;
                            let s1 = solid(at(s1p[0], s1p[1], s1p[2])) as usize;
                            let s2 = solid(at(s2p[0], s2p[1], s2p[2])) as usize;
                            let c = solid(at(cp2[0], cp2[1], cp2[2])) as usize;
                            ao[ci] = if s1 == 1 && s2 == 1 { 0 } else { 3 - (s1 + s2 + c) };
                        }
                    }
                    let mut vs = [Vertex::default(); 4];
                    for (ci, (cu, cv)) in [(0usize, 0usize), (1, 0), (1, 1), (0, 1)].iter().enumerate() {
                        let mut pp = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
                        pp[axis] += if sign > 0 { 1.0 } else { 0.0 };
                        pp[ua] += *cu as f32;
                        pp[va] += *cv as f32;
                        if b == WATER && axis == 1 && sign > 0 {
                            pp[1] -= 0.1;
                        }
                        let br = if emis { 1.0 } else { AO_LEVEL[ao[ci]] };
                        vs[ci] = vtx(pp, col, br, nrm, emis);
                    }
                    let flip = ao[0] + ao[2] < ao[1] + ao[3];
                    let q = if flip { [vs[1], vs[2], vs[3], vs[0]] } else { vs };
                    if b == WATER {
                        push_quad(&mut out.water, q);
                    } else {
                        push_quad(&mut out.opaque, q);
                    }
                }
            }
        }
    }
    out
}

/// Butun ustunni (barcha vertikal bo'laklar) bitta mesh qiladi. Cho'qqi: x,z — ustun boshiga nisbatan, y — mutlaq.
pub fn mesh_column(world: &World, cx: i32, cz: i32) -> MeshData {
    let (c0, c1) = world.section_range(cx, cz);
    let mut out = MeshData::default();
    for cy in c0..=c1 {
        let m = mesh_chunk(world, (cx, cy, cz));
        let dy = (cy * 16) as f32;
        for (src, dst) in [(m.opaque, &mut out.opaque), (m.water, &mut out.water)] {
            for part in src {
                for q in part.chunks_exact(4) {
                    let mut q4 = [q[0], q[1], q[2], q[3]];
                    for v in q4.iter_mut() {
                        v.p[1] += dy;
                    }
                    push_quad(dst, q4);
                }
            }
        }
    }
    out
}

/// Meshdagi chegaraviy qutilar (min, max).
pub fn bounds(m: &MeshData) -> ([f32; 3], [f32; 3]) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for part in m.opaque.iter().chain(m.water.iter()) {
        for v in part {
            for a in 0..3 {
                lo[a] = lo[a].min(v.p[a]);
                hi[a] = hi[a].max(v.p[a]);
            }
        }
    }
    if lo[0] > hi[0] {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;

    fn floor_chunk(w: &World, x: i64, z: i64) -> CP {
        let h = w.gen.height(x, z);
        (x.div_euclid(16) as i32, (h as i64).div_euclid(16) as i32, z.div_euclid(16) as i32)
    }

    #[test]
    fn bosh_havo_bolagi_bosh() {
        let w = World::new(1);
        let m = mesh_chunk(&w, (0, 4000, 0));
        assert!(m.is_empty());
    }

    #[test]
    fn toliq_qattiq_bolak_ichida_yuz_yoq() {
        let w = World::new(1);
        // Chuqur yer osti: hammasi tosh, qo'shnilari ham tosh
        let m = mesh_chunk(&w, (0, -200, 0));
        assert!(m.is_empty(), "yopiq tosh bo'lagida yuz bo'lmasligi kerak");
    }

    #[test]
    fn sirt_bolagi_faqat_ochiq_yuzlar() {
        let w = World::new(3);
        let cp = floor_chunk(&w, 40, 40);
        let m = mesh_chunk(&w, cp);
        assert!(m.quads() > 100, "sirt kam: {}", m.quads());
        // 16x16 bo'lakda tepa yuzlar soni ~256 dan ko'p emas + yonlar + daraxtlar: juda katta emas
        assert!(m.quads() < 6000, "ortiqcha yuz: {}", m.quads());
        for part in m.opaque.iter().chain(m.water.iter()) {
            assert_eq!(part.len() % 4, 0);
            assert!(part.len() <= MAX_VERTS);
            for v in part {
                for c in v.p {
                    assert!((-0.5..=16.5).contains(&c), "bo'lakdan tashqarida: {:?}", v.p);
                }
            }
        }
    }

    #[test]
    fn yolgiz_blok_olti_yuz() {
        let w = World::new(1);
        let y = 9000;
        let cp = (0, (y as i64).div_euclid(16) as i32, 0);
        w.set_block(5, y, 5, STONE);
        let m = mesh_chunk(&w, cp);
        assert_eq!(m.quads(), 6);
        // AO: yolg'iz blok — to'liq yorug'
        for v in &m.opaque[0] {
            assert_eq!(v.c[3], 255);
        }
    }

    #[test]
    fn ikki_blok_orasidagi_yuz_chizilmaydi() {
        let w = World::new(1);
        let y = 9000;
        let cp = (0, (y as i64).div_euclid(16) as i32, 0);
        w.set_block(5, y, 5, STONE);
        w.set_block(6, y, 5, STONE);
        let m = mesh_chunk(&w, cp);
        assert_eq!(m.quads(), 10);
    }

    #[test]
    fn chegaradagi_blok_qoshni_bolakni_hisobga_oladi() {
        let w = World::new(1);
        let y = 9000;
        let cp = (0, (y as i64).div_euclid(16) as i32, 0);
        w.set_block(15, y, 5, STONE);
        w.set_block(16, y, 5, STONE); // qo'shni bo'lakda
        let m = mesh_chunk(&w, cp);
        assert_eq!(m.quads(), 5, "umumiy yuz chizilmasligi kerak");
    }

    #[test]
    fn ao_burchakda_qorongi() {
        let w = World::new(1);
        let y = 9000;
        let cp = (0, (y as i64).div_euclid(16) as i32, 0);
        // pol 3x3 va ustida devor bloki
        for x in 4..7 {
            for z in 4..7 {
                w.set_block(x, y, z, STONE);
            }
        }
        w.set_block(5, y + 1, 5, STONE);
        let m = mesh_chunk(&w, cp);
        let dark = m.opaque[0].iter().any(|v| v.c[3] < 255);
        assert!(dark, "AO ishlamayapti");
    }

    #[test]
    fn suv_alohida_royxatda() {
        let w = World::new(11);
        for i in 0..4000i64 {
            let (x, z) = (i * 331, i * 173);
            if w.gen.height(x, z) < crate::gen::SEA - 6 {
                let cp = (x.div_euclid(16) as i32, (crate::gen::SEA as i64 - 1).div_euclid(16) as i32, z.div_euclid(16) as i32);
                let m = mesh_chunk(&w, cp);
                assert!(!m.water.is_empty(), "suv yuzasi yo'q");
                return;
            }
        }
        panic!("dengiz topilmadi");
    }

    #[test]
    fn ustun_meshi_bolaklar_yigindisi() {
        let w = World::new(3);
        let (cx, cz) = (2, 3);
        let col = mesh_column(&w, cx, cz);
        let (c0, c1) = w.section_range(cx, cz);
        let mut total = 0;
        for cy in c0..=c1 {
            total += mesh_chunk(&w, (cx, cy, cz)).quads();
        }
        assert_eq!(col.quads(), total);
        assert!(total > 100);
        let (lo, hi) = bounds(&col);
        assert!(hi[1] > lo[1] && lo[0] >= -0.5 && hi[0] <= 16.5);
    }
}
