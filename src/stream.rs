//! Dunyoni oqim bilan yuklash: o'yinchi atrofida kerakli ustunlar va uzoq relyef plitalarini aniqlaydi,
//! mesh qurishni fon oqimlariga beradi (o'yin kadrlarida qotish bo'lmasin), tayyor meshlarni qaytaradi.
use crate::lod::{self, unit};
use crate::mesh::{bounds, mesh_column, push_quad, MeshData};
use crate::tilecache::TileCache;
use crate::world::World;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};

/// Sifat darajalari: (qoplash yarim kengligi `h`, plita darajalari soni).
pub const QUALITY: [(i64, u32); 3] = [(4, 5), (6, 6), (8, 7)];
pub const QUALITY_NAMES: [&str; 3] = ["PAST", "O'RTA", "YUQORI"];

/// 4x4 plita guruhi bitta mesh bo'ladi (chizish chaqiruvlari kam bo'lsin).
pub const GROUP: i64 = 4;

#[derive(Clone, Copy, Hash, PartialEq, Eq, Debug)]
pub enum Key {
    Col(i32, i32),
    /// Plita guruhi: daraja, guruh koordinatalari va guruhdagi qaysi plitalar kiritilgani (16 bit).
    Batch { level: u32, bx: i64, bz: i64, mask: u16 },
}

pub struct Built {
    pub key: Key,
    pub mesh: MeshData,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Key {
    /// Mesh boshlanish nuqtasi (dunyo koordinatalarida; y har doim 0).
    pub fn origin(&self) -> [f64; 3] {
        match *self {
            Key::Col(cx, cz) => [cx as f64 * 16.0, 0.0, cz as f64 * 16.0],
            Key::Batch { level, bx, bz, .. } => {
                let g = (unit(level) * GROUP) as f64;
                [bx as f64 * g, 0.0, bz as f64 * g]
            }
        }
    }
}

struct Shared {
    jobs: Vec<(f32, Key)>,
    inflight: HashSet<Key>,
    quit: bool,
}

struct Queue {
    m: Mutex<Shared>,
    cv: Condvar,
}

pub struct Streamer {
    q: Arc<Queue>,
    rx: Receiver<Built>,
    want: HashSet<Key>,
    pub loaded: HashSet<Key>,
}

/// Berilgan joy va sifat uchun kerakli kalitlar (kalit, masofa).
pub fn wanted(px: f64, pz: f64, quality: usize) -> Vec<(Key, f32)> {
    let (h, levels) = QUALITY[quality.min(2)];
    let mut v = Vec::new();
    let (cx0, cx1, cz0, cz1) = lod::wanted_cols(px, pz, h);
    for cz in cz0..cz1 {
        for cx in cx0..cx1 {
            let dx = cx as f64 * 16.0 + 8.0 - px;
            let dz = cz as f64 * 16.0 + 8.0 - pz;
            v.push((Key::Col(cx as i32, cz as i32), (dx * dx + dz * dz).sqrt() as f32));
        }
    }
    for level in 1..=levels {
        let mut groups: HashMap<(i64, i64), u16> = HashMap::new();
        for (tx, tz) in lod::wanted_tiles(level, px, pz, h) {
            let (bx, bz) = (tx.div_euclid(GROUP), tz.div_euclid(GROUP));
            let bit = (tz.rem_euclid(GROUP) * GROUP + tx.rem_euclid(GROUP)) as u16;
            *groups.entry((bx, bz)).or_insert(0) |= 1 << bit;
        }
        let g = (unit(level) * GROUP) as f64;
        for ((bx, bz), mask) in groups {
            let dx = (bx as f64 + 0.5) * g - px;
            let dz = (bz as f64 + 0.5) * g - pz;
            // Yaqinroq daraja oldin; bir darajada masofa bo'yicha
            v.push((Key::Batch { level, bx, bz, mask }, (dx * dx + dz * dz).sqrt() as f32));
        }
    }
    v
}

fn build(world: &World, cache: &TileCache, key: Key) -> Built {
    match key {
        Key::Col(cx, cz) => {
            let mesh = mesh_column(world, cx, cz);
            let (min, max) = bounds(&mesh);
            Built { key, mesh, min, max }
        }
        Key::Batch { level, bx, bz, mask } => {
            let mut mesh = MeshData::default();
            let size = unit(level);
            for bit in 0..16i64 {
                if mask & (1 << bit) == 0 {
                    continue;
                }
                let (tx, tz) = (bx * GROUP + bit % GROUP, bz * GROUP + bit / GROUP);
                let verts = cache.get(&world.gen, level, tx, tz);
                let (ox, oz) = (((tx - bx * GROUP) * size) as f32, ((tz - bz * GROUP) * size) as f32);
                for q in verts.chunks_exact(4) {
                    let mut q4 = [q[0], q[1], q[2], q[3]];
                    for v in q4.iter_mut() {
                        v.p[0] += ox;
                        v.p[2] += oz;
                    }
                    push_quad(&mut mesh.opaque, q4);
                }
            }
            let (min, max) = bounds(&mesh);
            Built { key, mesh, min, max }
        }
    }
}

impl Streamer {
    /// `disk` — (kesh papkasi, versiya) yoki `None` (faqat xotira keshi).
    pub fn new(world: Arc<World>, workers: usize, disk: Option<(String, String)>) -> Streamer {
        let cache = Arc::new(TileCache::new(disk));
        let q = Arc::new(Queue {
            m: Mutex::new(Shared {
                jobs: Vec::new(),
                inflight: HashSet::new(),
                quit: false,
            }),
            cv: Condvar::new(),
        });
        let (tx, rx) = sync_channel::<Built>(48);
        for i in 0..workers.max(1) {
            let (q, w, tx, tc): (Arc<Queue>, Arc<World>, SyncSender<Built>, Arc<TileCache>) = (q.clone(), world.clone(), tx.clone(), cache.clone());
            let _ = std::thread::Builder::new().name(format!("mesh{i}")).spawn(move || loop {
                let key = {
                    let mut g = q.m.lock().unwrap();
                    loop {
                        if g.quit {
                            return;
                        }
                        // Eng yaqin ish (kichik masofa) oldin
                        if let Some(best) = g
                            .jobs
                            .iter()
                            .enumerate()
                            .min_by(|a, b| a.1 .0.partial_cmp(&b.1 .0).unwrap_or(std::cmp::Ordering::Equal))
                            .map(|(i, _)| i)
                        {
                            let (_, k) = g.jobs.swap_remove(best);
                            g.inflight.insert(k);
                            break k;
                        }
                        g = q.cv.wait(g).unwrap();
                    }
                };
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| build(&w, &tc, key)));
                q.m.lock().unwrap().inflight.remove(&key);
                if let Ok(b) = res {
                    if tx.send(b).is_err() {
                        return;
                    }
                }
            });
        }
        Streamer {
            q,
            rx,
            want: HashSet::new(),
            loaded: HashSet::new(),
        }
    }

    /// Kerakli ishlar ro'yxatini yangilaydi. Endi kerak bo'lmagan yuklangan kalitlar qaytariladi (GPU dan o'chirish uchun).
    /// `have` — GPU keshida allaqachon bor kalitlar: ular qayta qurilmaydi, darhol "yuklangan" hisoblanadi.
    pub fn update(&mut self, px: f64, pz: f64, quality: usize, have: impl Fn(&Key) -> bool) -> Vec<Key> {
        let list = wanted(px, pz, quality);
        self.want = list.iter().map(|(k, _)| *k).collect();
        for (k, _) in &list {
            if have(k) {
                self.loaded.insert(*k);
            }
        }
        let unload: Vec<Key> = self.loaded.iter().filter(|k| !self.want.contains(k)).copied().collect();
        for k in &unload {
            self.loaded.remove(k);
        }
        let mut g = self.q.m.lock().unwrap();
        let infl = g.inflight.clone();
        g.jobs = list
            .into_iter()
            .filter(|(k, _)| !self.loaded.contains(k) && !infl.contains(k))
            .map(|(k, d)| (d, k))
            .collect();
        drop(g);
        self.q.cv.notify_all();
        unload
    }

    /// Tayyor bo'lgan va hali kerak bo'lgan meshlar (eng ko'pi bilan `max`).
    pub fn poll(&mut self, max: usize) -> Vec<Built> {
        let mut out = Vec::new();
        while out.len() < max {
            match self.rx.try_recv() {
                Ok(b) => {
                    if self.want.contains(&b.key) {
                        self.loaded.insert(b.key);
                        out.push(b);
                    }
                }
                Err(_) => break,
            }
        }
        out
    }

    /// Navbatda va bajarilayotgan ishlar soni.
    pub fn pending(&self) -> usize {
        let g = self.q.m.lock().unwrap();
        g.jobs.len() + g.inflight.len()
    }

    pub fn is_wanted(&self, k: &Key) -> bool {
        self.want.contains(k)
    }
}

impl Drop for Streamer {
    fn drop(&mut self) {
        self.q.m.lock().unwrap().quit = true;
        self.q.cv.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn kalitlar_soni_va_yaqin_oldin() {
        for q in 0..3 {
            let w = wanted(100.0, -50.0, q);
            let cols = w.iter().filter(|(k, _)| matches!(k, Key::Col(..))).count();
            assert!(cols > 200 && cols < 1300, "ustunlar {cols}");
            let batches = w.iter().filter(|(k, _)| matches!(k, Key::Batch { .. })).count();
            assert!(batches > 20 && batches < 800, "guruhlar {batches}");
            let uniq: HashSet<_> = w.iter().map(|(k, _)| *k).collect();
            assert_eq!(uniq.len(), w.len(), "takroriy kalitlar");
        }
    }

    #[test]
    fn guruhlar_hamma_plitalarni_qoplaydi() {
        let (px, pz) = (-345.0, 777.0);
        let (h, levels) = QUALITY[1];
        let mut from_batches = HashSet::new();
        for (k, _) in wanted(px, pz, 1) {
            if let Key::Batch { level, bx, bz, mask } = k {
                for bit in 0..16i64 {
                    if mask & (1 << bit) != 0 {
                        from_batches.insert((level, bx * GROUP + bit % GROUP, bz * GROUP + bit / GROUP));
                    }
                }
            }
        }
        let mut direct = HashSet::new();
        for l in 1..=levels {
            for (tx, tz) in lod::wanted_tiles(l, px, pz, h) {
                direct.insert((l, tx, tz));
            }
        }
        assert_eq!(from_batches, direct);
    }

    #[test]
    fn oqim_mesh_quradi_va_olib_tashlaydi() {
        let w = Arc::new(World::new(5));
        let mut s = Streamer::new(w, 2, None);
        let unload = s.update(0.0, 0.0, 0, |_| false);
        assert!(unload.is_empty());
        let t0 = Instant::now();
        let mut got = Vec::new();
        while got.len() < 30 && t0.elapsed() < Duration::from_secs(60) {
            got.extend(s.poll(10));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(got.len() >= 30, "mesh kam keldi: {}", got.len());
        // eng yaqin ustun oldin keladi
        assert!(got.iter().any(|b| matches!(b.key, Key::Col(..)) && b.mesh.quads() > 0));
        // uzoqqa ko'chsak eskilari olib tashlanadi
        let unload = s.update(500000.0, 0.0, 0, |_| false);
        assert!(!unload.is_empty());
        assert!(s.loaded.is_empty());
    }

    #[test]
    fn plita_guruhi_cho_qqilari_chegarada() {
        let w = World::new(5);
        let key = Key::Batch { level: 3, bx: 1, bz: -1, mask: 0b0000_0000_0011_0001 };
        let b = build(&w, &TileCache::new(None), key);
        assert!(b.mesh.quads() > 0);
        let g = (unit(3) * GROUP) as f32;
        assert!(b.min[0] >= -60.0 && b.max[0] <= g + 60.0);
        assert!(b.min[2] >= -60.0 && b.max[2] <= g + 60.0);
    }

    #[test]
    fn keshdagi_kalitlar_qayta_qurilmaydi() {
        let w = Arc::new(World::new(5));
        let mut s = Streamer::new(w, 1, None);
        let cached: HashSet<Key> = wanted(0.0, 0.0, 0).into_iter().map(|(k, _)| k).collect();
        let unload = s.update(0.0, 0.0, 0, |k| cached.contains(k));
        assert!(unload.is_empty());
        assert_eq!(s.pending(), 0, "keshdagilar uchun ish bo'lmasligi kerak");
        assert_eq!(s.loaded.len(), cached.len());
        // uzoqqa o'tsak hammasi "kerak emas" bo'ladi, lekin xabar beriladi
        let unload = s.update(900000.0, 0.0, 0, |_| false);
        assert_eq!(unload.len(), cached.len());
    }
}
