//! Dunyo saqlash: bo'laklar (16x16x16), ustun balandliklari keshi, tahrirlar (buzish/qo'yish) va ularni saqlash.
use crate::blocks::*;
use crate::gen::{Gen, CS, CV, SEA};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};

pub type CP = (i32, i32, i32);

pub struct Chunk {
    pub b: Vec<u8>,
}

impl Chunk {
    pub fn is_air(&self) -> bool {
        self.b.iter().all(|&v| v == AIR)
    }
}

pub struct World {
    pub gen: Gen,
    chunks: RwLock<HashMap<CP, Arc<Chunk>>>,
    cols: Mutex<HashMap<(i32, i32), Arc<Vec<i32>>>>,
    dirty: Mutex<HashSet<CP>>,
}

#[inline]
pub fn chunk_of(x: i64, y: i64, z: i64) -> (CP, usize) {
    let cp = (
        x.div_euclid(16) as i32,
        y.div_euclid(16) as i32,
        z.div_euclid(16) as i32,
    );
    let i = (x.rem_euclid(16) + z.rem_euclid(16) * 16 + y.rem_euclid(16) * 256) as usize;
    (cp, i)
}

impl World {
    pub fn new(seed: u32) -> World {
        World {
            gen: Gen::new(seed),
            chunks: RwLock::new(HashMap::new()),
            cols: Mutex::new(HashMap::new()),
            dirty: Mutex::new(HashSet::new()),
        }
    }

    /// Ustun balandliklari (keshlanadi).
    pub fn col(&self, cx: i32, cz: i32) -> Arc<Vec<i32>> {
        if let Some(c) = self.cols.lock().unwrap().get(&(cx, cz)) {
            return c.clone();
        }
        let v = Arc::new(self.gen.heights(cx, cz));
        self.cols.lock().unwrap().insert((cx, cz), v.clone());
        v
    }

    /// Ustun bo'yicha eng past va eng baland sirt.
    pub fn col_span(&self, cx: i32, cz: i32) -> (i32, i32) {
        let c = self.col(cx, cz);
        (*c.iter().min().unwrap(), *c.iter().max().unwrap())
    }

    /// Chizish kerak bo'lgan vertikal bo'laklar oralig'i (cy dan cy gacha, ikkalasi ham kiradi).
    pub fn section_range(&self, cx: i32, cz: i32) -> (i32, i32) {
        let (lo, hi) = self.col_span(cx, cz);
        ((lo - 2).div_euclid(16), (hi.max(SEA) + 75).div_euclid(16))
    }

    pub fn chunk(&self, cp: CP) -> Arc<Chunk> {
        if let Some(c) = self.chunks.read().unwrap().get(&cp) {
            return c.clone();
        }
        let hs = self.col(cp.0, cp.2);
        let c = Arc::new(Chunk {
            b: self.gen.fill_chunk(cp, &hs),
        });
        self.chunks.write().unwrap().entry(cp).or_insert(c).clone()
    }

    pub fn block(&self, x: i64, y: i64, z: i64) -> u8 {
        let (cp, i) = chunk_of(x, y, z);
        self.chunk(cp).b[i]
    }

    /// Blokni o'zgartiradi. Qayta chizish kerak bo'lgan bo'laklar ro'yxatini qaytaradi.
    pub fn set_block(&self, x: i64, y: i64, z: i64, v: u8) -> Vec<CP> {
        let (cp, i) = chunk_of(x, y, z);
        let old = self.chunk(cp);
        if old.b[i] == v {
            return Vec::new();
        }
        let mut nb = old.b.clone();
        nb[i] = v;
        self.chunks.write().unwrap().insert(cp, Arc::new(Chunk { b: nb }));
        self.dirty.lock().unwrap().insert(cp);
        let (lx, ly, lz) = (x.rem_euclid(16), y.rem_euclid(16), z.rem_euclid(16));
        let rng = |l: i64| -> Vec<i32> {
            let mut r = vec![0];
            if l == 0 {
                r.push(-1);
            }
            if l == 15 {
                r.push(1);
            }
            r
        };
        let mut out = Vec::new();
        for &dx in &rng(lx) {
            for &dy in &rng(ly) {
                for &dz in &rng(lz) {
                    out.push((cp.0 + dx, cp.1 + dy, cp.2 + dz));
                }
            }
        }
        out
    }

    /// 18x18x18 "yostiqlangan" nusxa: bo'lak + atrofdagi bir qavat (yuz va AO uchun). Indeks: (x+1) + (z+1)*18 + (y+1)*324.
    pub fn padded(&self, cp: CP) -> Vec<u8> {
        let mut p = vec![AIR; 18 * 18 * 18];
        let span = |d: i32| -> (std::ops::Range<usize>, usize) {
            match d {
                -1 => (15..16, 0),
                0 => (0..16, 1),
                _ => (0..1, 17),
            }
        };
        for dy in -1..=1 {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let c = self.chunk((cp.0 + dx, cp.1 + dy, cp.2 + dz));
                    let (rx, px) = span(dx);
                    let (ry, py) = span(dy);
                    let (rz, pz) = span(dz);
                    for (iy, ly) in ry.clone().enumerate() {
                        for (iz, lz) in rz.clone().enumerate() {
                            for (ix, lx) in rx.clone().enumerate() {
                                p[(px + ix) + (pz + iz) * 18 + (py + iy) * 324] = c.b[lx + lz * 16 + ly * 256];
                            }
                        }
                    }
                }
            }
        }
        p
    }

    /// O'yinchidan uzoq (ustun bo'yicha `radius` dan katta) tahrirlanmagan bo'laklarni xotiradan chiqaradi.
    pub fn evict(&self, ccx: i32, ccz: i32, radius: i32) {
        let far = |cx: i32, cz: i32| (cx - ccx).abs().max((cz - ccz).abs()) > radius;
        let dirty = self.dirty.lock().unwrap().clone();
        self.chunks
            .write()
            .unwrap()
            .retain(|cp, _| dirty.contains(cp) || !far(cp.0, cp.2));
        self.cols.lock().unwrap().retain(|k, _| !far(k.0, k.1));
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.read().unwrap().len()
    }

    pub fn dirty_count(&self) -> usize {
        self.dirty.lock().unwrap().len()
    }

    /// Tahrirlangan bo'laklarni baytlarga aylantiradi.
    pub fn save_edits(&self) -> Vec<u8> {
        let dirty: Vec<CP> = self.dirty.lock().unwrap().iter().copied().collect();
        let mut out = b"GCW1".to_vec();
        out.extend_from_slice(&(dirty.len() as u32).to_le_bytes());
        let map = self.chunks.read().unwrap();
        for cp in dirty {
            if let Some(c) = map.get(&cp) {
                let r = rle_encode(&c.b);
                for v in [cp.0, cp.1, cp.2] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                out.extend_from_slice(&(r.len() as u32).to_le_bytes());
                out.extend_from_slice(&r);
            }
        }
        out
    }

    /// `save_edits` natijasini qaytadan yuklaydi. Noto'g'ri bo'lsa `false`.
    pub fn load_edits(&self, d: &[u8]) -> bool {
        if d.len() < 8 || &d[0..4] != b"GCW1" {
            return false;
        }
        let rd = |o: usize| -> Option<u32> { Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?)) };
        let Some(n) = rd(4) else { return false };
        let mut o = 8;
        let mut loaded = Vec::new();
        for _ in 0..n {
            let (Some(a), Some(b), Some(c), Some(len)) = (rd(o), rd(o + 4), rd(o + 8), rd(o + 12)) else {
                return false;
            };
            o += 16;
            let Some(rle) = d.get(o..o + len as usize) else { return false };
            o += len as usize;
            let Some(blocks) = rle_decode(rle, CV) else { return false };
            loaded.push(((a as i32, b as i32, c as i32), blocks));
        }
        let mut map = self.chunks.write().unwrap();
        let mut dirty = self.dirty.lock().unwrap();
        for (cp, b) in loaded {
            map.insert(cp, Arc::new(Chunk { b }));
            dirty.insert(cp);
        }
        true
    }
}

/// Oddiy ketma-ket takrorlanish siqish: (qiymat, uzunlik u16) uchliklari.
pub fn rle_encode(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let v = b[i];
        let mut n = 1usize;
        while i + n < b.len() && b[i + n] == v && n < 65535 {
            n += 1;
        }
        out.push(v);
        out.extend_from_slice(&(n as u16).to_le_bytes());
        i += n;
    }
    out
}

pub fn rle_decode(r: &[u8], want: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(want);
    for t in r.chunks(3) {
        if t.len() != 3 {
            return None;
        }
        let n = u16::from_le_bytes([t[1], t[2]]) as usize;
        out.extend(std::iter::repeat(t[0]).take(n));
        if out.len() > want {
            return None;
        }
    }
    if out.len() == want {
        Some(out)
    } else {
        None
    }
}

/// Bo'lak dunyo koordinatalaridagi boshlanishi.
pub fn chunk_origin(cp: CP) -> (i64, i64, i64) {
    (cp.0 as i64 * CS as i64, cp.1 as i64 * CS as i64, cp.2 as i64 * CS as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blok_yozish_va_oqish() {
        let w = World::new(1);
        let (x, z) = (37, -21);
        let h = w.gen.height(x, z) as i64;
        let y = h + 100;
        assert_eq!(w.block(x, y, z), AIR);
        w.set_block(x, y, z, PINK);
        assert_eq!(w.block(x, y, z), PINK);
        assert_eq!(w.block(x + 1, y, z), AIR);
        w.set_block(x, y, z, AIR);
        assert_eq!(w.block(x, y, z), AIR);
    }

    #[test]
    fn manfiy_koordinata() {
        let (cp, i) = chunk_of(-1, -1, -1);
        assert_eq!(cp, (-1, -1, -1));
        assert_eq!(i, 15 + 15 * 16 + 15 * 256);
        let (cp, i) = chunk_of(-16, 0, 16);
        assert_eq!(cp, (-1, 0, 1));
        assert_eq!(i, 0);
    }

    #[test]
    fn chegara_tahriri_qoshnilarni_belgilaydi() {
        let w = World::new(2);
        let a = w.set_block(16, 5008, 16, STONE); // bo'lak burchagi: 8 ta bo'lak
        assert_eq!(a.len(), 8);
        let b = w.set_block(24, 5016, 24, STONE); // markaz: 1 ta
        assert_eq!(b.len(), 1);
        let c = w.set_block(31, 5018, 24, STONE); // yon chegarasi: 2 ta
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn yostiqlangan_nusxa_blok_bilan_mos() {
        let w = World::new(4);
        let cp = (3, 2, -4);
        let p = w.padded(cp);
        let o = chunk_origin(cp);
        for &(x, y, z) in &[(-1i64, 0i64, 0i64), (16, 5, 5), (0, -1, 0), (7, 16, 3), (-1, -1, -1), (16, 16, 16), (5, 5, -1), (5, 5, 16), (8, 8, 8)] {
            let pi = (x + 1) as usize + (z + 1) as usize * 18 + (y + 1) as usize * 324;
            assert_eq!(p[pi], w.block(o.0 + x, o.1 + y, o.2 + z), "({x},{y},{z})");
        }
    }

    #[test]
    fn saqlash_va_yuklash() {
        let w = World::new(9);
        let y = w.gen.height(5, 5) as i64 + 200;
        w.set_block(5, y, 5, CRYSTAL);
        w.set_block(-40, y, 70, WHITE);
        let data = w.save_edits();
        let w2 = World::new(9);
        assert!(w2.load_edits(&data));
        assert_eq!(w2.block(5, y, 5), CRYSTAL);
        assert_eq!(w2.block(-40, y, 70), WHITE);
        assert_eq!(w2.dirty_count(), 2);
        assert!(!w2.load_edits(b"xato"));
    }

    #[test]
    fn rle_aylanadi() {
        let mut v = vec![3u8; 100];
        v.extend(vec![0u8; 3996]);
        let r = rle_encode(&v);
        assert!(r.len() < 20);
        assert_eq!(rle_decode(&r, 4096).unwrap(), v);
        assert!(rle_decode(&r, 10).is_none());
    }

    #[test]
    fn evict_tahrirlanganni_saqlaydi() {
        let w = World::new(1);
        let _ = w.chunk((100, 0, 100));
        let y = w.gen.height(0, 0) as i64 + 100;
        w.set_block(1600, y, 1600, STONE);
        w.evict(0, 0, 4);
        assert!(w.chunk_count() >= 1);
        assert_eq!(w.block(1600, y, 1600), STONE);
    }
}
