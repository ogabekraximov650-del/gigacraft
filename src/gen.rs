//! Dunyo generatsiyasi: balandlik xaritasi, biomlar, daraxtlar va kristallar — hammasi xeshga asoslangan,
//! shuning uchun ixtiyoriy joyni mustaqil (qo'shni bo'laklarsiz) va bir xil natija bilan qayta hosil qilish mumkin.
use crate::blocks::*;
use crate::math::smoothstep;
use crate::noise::*;

pub const CS: i32 = 16;
pub const CV: usize = (CS * CS * CS) as usize;
/// Dengiz sathi (blok birligida; 1 blok = 25 sm).
pub const SEA: i32 = 40;

pub const TREE_CELL: i64 = 14;
const CRYS_CELL: i64 = 80;

#[derive(Clone, Copy)]
pub struct Gen {
    pub seed: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Tree {
    pub x: i64,
    pub z: i64,
    pub base: i32,
    pub th: i32,
    pub rx: f32,
    pub ry: f32,
    pub hash: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Spire {
    pub x: i64,
    pub z: i64,
    pub base: i32,
    pub h: i32,
    pub rb: f32,
    pub lean: f32,
}

fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b)
}

impl Gen {
    pub fn new(seed: u32) -> Gen {
        Gen { seed }
    }

    /// Uzluksiz yer balandligi (blok birligida).
    pub fn height_f(&self, x: f64, z: f64) -> f32 {
        let s = self.seed;
        let cont = fbm2(s, x / 12000.0, z / 12000.0, 5);
        let hills = fbm2(s.wrapping_add(101), x / 1400.0, z / 1400.0, 4);
        let detail = fbm2(s.wrapping_add(202), x / 90.0, z / 90.0, 3);
        let rid = 1.0 - (2.0 * fbm2(s.wrapping_add(303), x / 3500.0, z / 3500.0, 4) - 1.0).abs();
        let m = smoothstep(0.55, 0.76, cont) * rid * rid;
        SEA as f32 + (cont - 0.47) * 520.0 + (hills - 0.5) * 120.0 + (detail - 0.5) * 16.0 + m * 1100.0
    }

    /// Butun bloklardagi sirt balandligi (eng yuqori qattiq blokning y si).
    pub fn height(&self, x: i64, z: i64) -> i32 {
        self.height_f(x as f64 + 0.5, z as f64 + 0.5).floor() as i32
    }

    pub fn snowline(&self, x: f64, z: f64) -> f32 {
        let t = fbm2(self.seed.wrapping_add(404), x / 20000.0, z / 20000.0, 3);
        SEA as f32 + 700.0 + (t - 0.5) * 500.0
    }

    pub fn rockline(&self, x: f64, z: f64) -> f32 {
        let n = vnoise2(self.seed.wrapping_add(606), x / 60.0, z / 60.0);
        SEA as f32 + 420.0 + (n - 0.5) * 160.0
    }

    /// O'rmon zichligi [0,1].
    pub fn forest(&self, x: f64, z: f64) -> f32 {
        fbm2(self.seed.wrapping_add(505), x / 700.0, z / 700.0, 3)
    }

    /// Sirt bloki turi: qum / qor / tosh / o't.
    pub fn surface(&self, x: i64, z: i64, h: i32) -> u8 {
        if h <= SEA + 2 {
            return SAND;
        }
        let (fx, fz) = (x as f64, z as f64);
        let hf = h as f32;
        if hf > self.snowline(fx, fz) {
            SNOW
        } else if hf > self.rockline(fx, fz) {
            STONE
        } else {
            GRASS
        }
    }

    /// Bo'lak ustuni (cx,cz) uchun 16x16 balandliklar (indeks lx + lz*16).
    pub fn heights(&self, cx: i32, cz: i32) -> Vec<i32> {
        let mut v = vec![0; 256];
        for lz in 0..16 {
            for lx in 0..16 {
                v[(lx + lz * 16) as usize] = self.height(cx as i64 * 16 + lx as i64, cz as i64 * 16 + lz as i64);
            }
        }
        v
    }

    pub fn tree_in_cell(&self, cx: i64, cz: i64) -> Option<Tree> {
        let hh = hash2(self.seed.wrapping_add(11), cx, cz);
        let x = cx * TREE_CELL + (hh % TREE_CELL as u32) as i64;
        let z = cz * TREE_CELL + ((hh >> 8) % TREE_CELL as u32) as i64;
        let dens = ((self.forest(x as f64, z as f64) - 0.38) * 1.6).clamp(0.0, 0.55);
        if unit(hash2(self.seed.wrapping_add(12), cx, cz)) >= dens {
            return None;
        }
        let base = self.height(x, z);
        if self.surface(x, z, base) != GRASS {
            return None;
        }
        Some(Tree {
            x,
            z,
            base,
            th: 16 + ((hh >> 16) % 14) as i32,
            rx: 6.0 + ((hh >> 20) & 7) as f32 * 0.6,
            ry: 5.0 + ((hh >> 24) & 3) as f32 * 0.8,
            hash: hh,
        })
    }

    pub fn spires_in_cell(&self, cx: i64, cz: i64) -> Vec<Spire> {
        let hh = hash2(self.seed.wrapping_add(21), cx, cz);
        if unit(hh) >= 0.09 {
            return Vec::new();
        }
        let ox = cx * CRYS_CELL + 12 + ((hh >> 4) % (CRYS_CELL as u32 - 24)) as i64;
        let oz = cz * CRYS_CELL + 12 + ((hh >> 12) % (CRYS_CELL as u32 - 24)) as i64;
        if self.height(ox, oz) <= SEA + 3 {
            return Vec::new();
        }
        let n = 2 + (hh >> 20) % 3;
        let mut out = Vec::new();
        for i in 0..n {
            let h2 = hash2(self.seed.wrapping_add(22 + i), cx, cz);
            let (dx, dz) = if i == 0 {
                (0, 0)
            } else {
                (((h2 % 13) as i64) - 6, (((h2 >> 8) % 13) as i64) - 6)
            };
            let (x, z) = (ox + dx, oz + dz);
            let r = unit(h2 >> 3);
            out.push(Spire {
                x,
                z,
                base: self.height(x, z) - 2,
                h: if i == 0 { 28 + (r * 40.0) as i32 } else { 12 + (r * 20.0) as i32 },
                rb: if i == 0 { 3.6 } else { 2.4 },
                lean: (unit(h2 >> 11) - 0.5) * 0.5,
            });
        }
        out
    }

    /// Bo'lak (cx,cy,cz) bloklarini hosil qiladi; `hs` — shu ustun balandliklari (`heights`).
    pub fn fill_chunk(&self, cp: (i32, i32, i32), hs: &[i32]) -> Vec<u8> {
        let (cx, cy, cz) = cp;
        let mut b = vec![AIR; CV];
        let (x0, y0, z0) = (cx as i64 * 16, cy as i64 * 16, cz as i64 * 16);
        for lz in 0..16usize {
            for lx in 0..16usize {
                let h = hs[lx + lz * 16];
                let (wx, wz) = (x0 + lx as i64, z0 + lz as i64);
                let surf = self.surface(wx, wz, h);
                let sub = match surf {
                    GRASS => DIRT,
                    SAND => SAND,
                    SNOW => SNOW,
                    _ => STONE,
                };
                let depth = match surf {
                    GRASS | SAND => 5,
                    SNOW => 2,
                    _ => 0,
                };
                for ly in 0..16usize {
                    let y = (y0 + ly as i64) as i32;
                    let v = if y > h {
                        if y <= SEA {
                            WATER
                        } else {
                            AIR
                        }
                    } else if y == h {
                        surf
                    } else if y > h - 1 - depth {
                        sub
                    } else {
                        STONE
                    };
                    b[lx + lz * 16 + ly * 256] = v;
                }
            }
        }
        self.decorate(&mut b, x0, y0, z0);
        b
    }

    fn decorate(&self, b: &mut [u8], x0: i64, y0: i64, z0: i64) {
        // Daraxtlar
        let (ca, cb) = (floor_div(x0 - 12, TREE_CELL), floor_div(x0 + 15 + 12, TREE_CELL));
        let (da, db) = (floor_div(z0 - 12, TREE_CELL), floor_div(z0 + 15 + 12, TREE_CELL));
        for cz in da..=db {
            for cx in ca..=cb {
                let Some(t) = self.tree_in_cell(cx, cz) else { continue };
                let top = t.base + t.th + t.ry.ceil() as i32 + 1;
                if (top as i64) < y0 || (t.base as i64) > y0 + 15 {
                    continue;
                }
                self.put_tree(b, &t, x0, y0, z0);
            }
        }
        // Kristallar
        let (ka, kb) = (floor_div(x0 - 12, CRYS_CELL), floor_div(x0 + 15 + 12, CRYS_CELL));
        let (la, lb) = (floor_div(z0 - 12, CRYS_CELL), floor_div(z0 + 15 + 12, CRYS_CELL));
        for cz in la..=lb {
            for cx in ka..=kb {
                for s in self.spires_in_cell(cx, cz) {
                    if ((s.base + s.h + 2) as i64) < y0 || (s.base as i64) > y0 + 15 {
                        continue;
                    }
                    self.put_spire(b, &s, x0, y0, z0);
                }
            }
        }
    }

    fn put_tree(&self, b: &mut [u8], t: &Tree, x0: i64, y0: i64, z0: i64) {
        let cyc = (t.base + t.th) as f32;
        for ly in 0..16i64 {
            let y = (y0 + ly) as i32;
            for lz in 0..16i64 {
                for lx in 0..16i64 {
                    let (wx, wz) = (x0 + lx, z0 + lz);
                    let i = (lx + lz * 16 + ly * 256) as usize;
                    if b[i] != AIR {
                        continue;
                    }
                    // Tana 2x2
                    if y > t.base && y <= t.base + t.th && (wx == t.x || wx == t.x + 1) && (wz == t.z || wz == t.z + 1) {
                        b[i] = LOG;
                        continue;
                    }
                    let dx = (wx - t.x) as f32 - 0.5;
                    let dz = (wz - t.z) as f32 - 0.5;
                    let dy = y as f32 - cyc;
                    let e = (dx * dx + dz * dz) / (t.rx * t.rx) + dy * dy / (t.ry * t.ry);
                    if e <= 1.0 && hash3(t.hash, wx, y as i64, wz) & 7 != 0 {
                        b[i] = LEAF;
                    }
                }
            }
        }
    }

    fn put_spire(&self, b: &mut [u8], s: &Spire, x0: i64, y0: i64, z0: i64) {
        for ly in 0..16i64 {
            let y = (y0 + ly) as i32;
            let t = y - s.base;
            if t < 0 || t > s.h {
                continue;
            }
            let tf = t as f32;
            let r = s.rb * (1.0 - tf / s.h as f32) + 0.45;
            let shift = tf * s.lean;
            for lz in 0..16i64 {
                for lx in 0..16i64 {
                    let (wx, wz) = (x0 + lx, z0 + lz);
                    let dx = (wx - s.x) as f32 - shift;
                    let dz = (wz - s.z) as f32;
                    if dx.abs().max(dz.abs()) <= r {
                        let i = (lx + lz * 16 + ly * 256) as usize;
                        if b[i] == AIR || b[i] == LEAF {
                            b[i] = CRYSTAL;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balandlik_barqaror_va_oraliqda() {
        let g = Gen::new(7);
        assert_eq!(g.height(100, -50), g.height(100, -50));
        let mut lo = i32::MAX;
        let mut hi = i32::MIN;
        for i in 0..400 {
            let h = g.height(i * 997, -i * 1213);
            lo = lo.min(h);
            hi = hi.max(h);
        }
        assert!(lo > -600 && hi < 2000, "{lo}..{hi}");
        assert!(hi - lo > 40, "tekis dunyo: {lo}..{hi}");
    }

    #[test]
    fn ustun_tuzilishi_tosh_osti_qattiq() {
        let g = Gen::new(3);
        let (cx, cz) = (5, -9);
        let hs = g.heights(cx, cz);
        let h = hs[0];
        let cy = h.div_euclid(16);
        let b = g.fill_chunk((cx, cy, cz), &hs);
        let ly = h.rem_euclid(16) as usize;
        assert!(solid(b[ly * 256]), "sirt bloki qattiq bo'lishi kerak");
        if ly > 0 {
            assert!(solid(b[(ly - 1) * 256]));
        }
        let above = g.fill_chunk((cx, cy + 40, cz), &hs);
        assert!(above.iter().all(|&v| v == AIR), "baland havo bo'sh");
    }

    #[test]
    fn suv_dengiz_sathidan_past() {
        let g = Gen::new(11);
        // dengiz tubini qidiramiz
        for i in 0..4000 {
            let (x, z) = (i * 331, i * 173);
            let h = g.height(x, z);
            if h < SEA - 6 {
                let (cx, cz) = ((x.div_euclid(16)) as i32, (z.div_euclid(16)) as i32);
                let hs = g.heights(cx, cz);
                let cy = (SEA - 1).div_euclid(16);
                let b = g.fill_chunk((cx, cy, cz), &hs);
                let lx = x.rem_euclid(16) as usize;
                let lz = z.rem_euclid(16) as usize;
                let ly = (SEA - 1).rem_euclid(16) as usize;
                assert_eq!(b[lx + lz * 16 + ly * 256], WATER);
                return;
            }
        }
        panic!("dengiz topilmadi");
    }

    #[test]
    fn daraxt_va_kristall_uchraydi() {
        let g = Gen::new(5);
        let mut trees = 0;
        let mut crys = 0;
        for cz in -60..60 {
            for cx in -60..60 {
                if g.tree_in_cell(cx, cz).is_some() {
                    trees += 1;
                }
            }
        }
        for cz in -60..60 {
            for cx in -60..60 {
                crys += g.spires_in_cell(cx, cz).len();
            }
        }
        assert!(trees > 50, "daraxt kam: {trees}");
        assert!(crys > 10, "kristall kam: {crys}");
    }

    #[test]
    fn bolak_chegarasida_daraxt_uzilmaydi() {
        // Daraxt bir necha bo'lakka cho'zilganda har bir bo'lak o'z qismini mustaqil hosil qiladi.
        let g = Gen::new(5);
        for cz in -200..200i64 {
            for cx in -200..200i64 {
                if let Some(t) = g.tree_in_cell(cx, cz) {
                    let (bx, bz) = (t.x.div_euclid(16) as i32, t.z.div_euclid(16) as i32);
                    let cy = (t.base + 3).div_euclid(16);
                    let mut found = false;
                    for dz in -1..=1 {
                        for dx in -1..=1 {
                            let hs = g.heights(bx + dx, bz + dz);
                            let b = g.fill_chunk((bx + dx, cy, bz + dz), &hs);
                            if b.iter().any(|&v| v == LOG) {
                                found = true;
                            }
                        }
                    }
                    assert!(found, "tana topilmadi {:?}", t);
                    return;
                }
            }
        }
        panic!("daraxt yo'q");
    }
}
