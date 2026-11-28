//! Ilova: o'yin mantig'i + oqim bilan yuklash + GPU resurslari. Platformadan mustaqil (Android'da ham, testlarda ham shu).
use crate::game::{decode_save, encode_save, Game};
use crate::hud::Hud;
use crate::mesh::{bounds, mesh_column};
use crate::render::{GpuMesh, Renderer, Stats, View};
use crate::sky;
use crate::stream::{Built, Key, Streamer, QUALITY};

/// Dunyo yaratish yoki plita kodi o'zgarsa oshiriladi (diskdagi eski kesh avtomatik o'chadi).
pub const CACHE_VERSION: u32 = 1;
/// GPU dagi keshning eng ko'p to'rtburchak soni (sifat bo'yicha).
const GPU_QUADS: [usize; 3] = [150_000, 300_000, 500_000];
use crate::text::Atlas;
use crate::ui::{self, Layout, Mode};
use crate::world::World;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

pub const SEED: u32 = 20_261_128;
const FONT: &[u8] = include_bytes!("../assets/font.ttf");

pub enum TouchEv {
    Down(i32, f32, f32),
    Move(i32, f32, f32),
    Up(i32),
    Cancel,
}

pub struct App {
    pub game: Game,
    pub stats: Stats,
    renderer: Renderer,
    atlas: Atlas,
    streamer: Streamer,
    scene: HashMap<Key, GpuMesh>,
    /// Endi kerak emas, lekin o'rniga yangisi tayyor bo'lguncha ko'rinib turadigan meshlar (teshiklar bo'lmasin).
    stale: HashMap<Key, f32>,
    dir: String,
    quality_applied: usize,
    /// Oqim hisoblash nuqtasi: o'yinchi 24 blokdan ko'p uzoqlashgandagina siljiydi (halqalar tez-tez almashmasin).
    anchor: (f64, f64),
    last_anchor: (f64, f64),
    last_used: HashMap<Key, u64>,
    tick: u64,
    since_stream: f32,
    since_evict: f32,
    since_save: f32,
    started: Instant,
    pub fov: f32,
}

fn save_path(dir: &str) -> String {
    format!("{dir}/world.bin")
}

impl App {
    /// GL konteksti joriy bo'lishi shart. `dir` — saqlash papkasi (bo'sh bo'lsa saqlanmaydi).
    pub fn new(dir: &str) -> Result<App, String> {
        let world = Arc::new(World::new(SEED));
        let mut saved = None;
        if !dir.is_empty() {
            if let Ok(bytes) = std::fs::read(save_path(dir)) {
                if let Some((s, edits)) = decode_save(&bytes) {
                    world.load_edits(edits);
                    saved = Some(s);
                }
            }
        }
        let atlas = Atlas::build(FONT, 48.0).ok_or("shrift atlasi qurilmadi")?;
        let renderer = Renderer::new(&atlas)?;
        let mut game = Game::new(world.clone(), saved);
        if !dir.is_empty() {
            let crash = format!("{dir}/crash.txt");
            let flag = format!("{dir}/running.flag");
            if let Ok(t) = std::fs::read_to_string(&crash) {
                let short: String = t.chars().filter(|c| c.is_ascii() && *c != '\n').take(110).collect();
                game.toast = Some((format!("OLDINGI YIQILISH: {short}"), 20.0));
                let _ = std::fs::remove_file(&crash);
            } else if std::path::Path::new(&flag).exists() {
                game.toast = Some(("OLDINGI SAFAR YIQILGAN (EHTIMOL XOTIRA)".to_string(), 10.0));
            }
            let _ = std::fs::write(&flag, b"1");
        }
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).saturating_sub(1).clamp(1, 3);
        let disk = if dir.is_empty() {
            None
        } else {
            Some((format!("{dir}/cache"), format!("v{CACHE_VERSION}-s{SEED}")))
        };
        let streamer = Streamer::new(world, workers, disk);
        Ok(App {
            game,
            stats: Stats::default(),
            renderer,
            atlas,
            streamer,
            scene: HashMap::new(),
            stale: HashMap::new(),
            dir: dir.to_string(),
            quality_applied: usize::MAX,
            anchor: (f64::MAX, f64::MAX),
            last_anchor: (f64::MAX, f64::MAX),
            last_used: HashMap::new(),
            tick: 0,
            since_stream: 10.0,
            since_evict: 0.0,
            since_save: 0.0,
            started: Instant::now(),
            fov: 1.15,
        })
    }

    pub fn touch(&mut self, e: TouchEv) {
        match e {
            TouchEv::Down(id, x, y) => self.game.touch_down(id, x, y),
            TouchEv::Move(id, x, y) => self.game.touch_move(id, x, y),
            TouchEv::Up(id) => self.game.touch_up(id),
            TouchEv::Cancel => self.game.touch_cancel_all(),
        }
    }

    /// Orqaga tugmasi: pauza/blok oynasini ochadi yoki yopadi. Har doim ishlatiladi (`true`).
    pub fn back(&mut self) -> bool {
        self.game.mode = match self.game.mode {
            Mode::Play => Mode::Pause,
            _ => Mode::Play,
        };
        self.game.touches.clear();
        true
    }

    pub fn save(&mut self) {
        if self.dir.is_empty() {
            return;
        }
        let bytes = encode_save(&self.game.saved(), &self.game.world.save_edits());
        let tmp = format!("{}.tmp", save_path(&self.dir));
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, save_path(&self.dir));
        }
        self.since_save = 0.0;
    }

    /// Toza chiqish belgisi: pauza/yopishda olib tashlanadi, ishga tushganda qo'yiladi.
    pub fn mark(&self, running: bool) {
        if self.dir.is_empty() {
            return;
        }
        let flag = format!("{}/running.flag", self.dir);
        if running {
            let _ = std::fs::write(&flag, b"1");
        } else {
            let _ = std::fs::remove_file(&flag);
        }
    }

    pub fn pending(&self) -> usize {
        self.streamer.pending()
    }

    pub fn loaded_meshes(&self) -> usize {
        self.scene.len()
    }

    /// Ko'rinish masofasi (blok): tuman va uzoq kesim tekisligi shunga bog'liq.
    pub fn view_dist(&self) -> f32 {
        let (h, levels) = QUALITY[self.game.quality.min(2)];
        (h as f32) * 32.0 * (1u64 << levels) as f32 * 0.92
    }

    fn drop_mesh(&mut self, k: &Key) {
        if let Some(mut m) = self.scene.remove(k) {
            m.free();
        }
    }

    fn put_mesh(&mut self, b: Built) {
        let k = b.key;
        self.stale.remove(&k);
        let m = GpuMesh::upload(&b);
        if let Some(mut old) = self.scene.insert(k, m) {
            old.free();
        }
    }

    fn update_streaming(&mut self, dt: f32) {
        self.since_stream += dt;
        self.since_evict += dt;
        let p = self.game.player.pos;
        // Gisteresis: nuqta kichik harakatlarda qotib turadi
        let far = (p[0] - self.anchor.0).abs().max((p[2] - self.anchor.1).abs());
        if self.anchor.0 == f64::MAX || far > 24.0 {
            self.anchor = (p[0], p[2]);
        }
        if self.quality_applied != self.game.quality || self.anchor != self.last_anchor || self.since_stream > 1.5 {
            self.quality_applied = self.game.quality;
            let have: HashSet<Key> = self.scene.keys().copied().collect();
            let unload = self.streamer.update(self.anchor.0, self.anchor.1, self.game.quality, |k| have.contains(k));
            for k in unload {
                if self.scene.contains_key(&k) {
                    self.stale.insert(k, 0.0);
                }
            }
            // Yana kerak bo'lib qolgan keshdagi meshlar eskirgan ro'yxatdan chiqadi
            let wanted: Vec<Key> = self.stale.keys().copied().filter(|k| self.streamer.is_wanted(k)).collect();
            for k in wanted {
                self.stale.remove(&k);
            }
            self.last_anchor = self.anchor;
            self.since_stream = 0.0;
        }
        if self.since_evict > 4.0 {
            let (h, _) = QUALITY[self.game.quality.min(2)];
            self.game.world.evict((p[0] / 16.0).floor() as i32, (p[2] / 16.0).floor() as i32, (h * 2 + 8) as i32);
            self.since_evict = 0.0;
        }
        // GPU ga yuklash: kadr vaqtini ushlab turish uchun cheklangan
        let t0 = Instant::now();
        loop {
            let got = self.streamer.poll(1);
            if got.is_empty() {
                break;
            }
            for b in got {
                self.put_mesh(b);
            }
            if t0.elapsed().as_micros() > 4000 {
                break;
            }
        }
        // O'rniga yangisi tayyor bo'lgach eskisi chizilmaydi (lekin keshda qoladi: qaytsangiz tayyor turadi)
        let idle = self.streamer.pending() == 0;
        let mut hide = Vec::new();
        for (k, age) in self.stale.iter_mut() {
            *age += dt;
            if (idle && *age > 0.4) || *age > 12.0 {
                hide.push(*k);
            }
        }
        for k in hide {
            self.stale.remove(&k);
        }
        // GPU keshi chegarasi: eng uzoq vaqt kerak bo'lmaganlarni o'chiramiz
        self.tick += 1;
        if self.tick % 30 == 0 {
            self.trim_gpu_cache();
        }
        // Tahrirlangan ustunlarni darhol qayta quramiz
        let cps: Vec<_> = self.game.dirty.drain(..).collect();
        let cols: HashSet<(i32, i32)> = cps.iter().map(|c| (c.0, c.2)).collect();
        for (cx, cz) in cols {
            let key = Key::Col(cx, cz);
            if self.streamer.loaded.contains(&key) {
                let mesh = mesh_column(&self.game.world, cx, cz);
                let (min, max) = bounds(&mesh);
                self.put_mesh(Built { key, mesh, min, max });
            }
        }
    }

    fn is_visible(&self, k: &Key) -> bool {
        self.streamer.is_wanted(k) || self.stale.contains_key(k)
    }

    fn trim_gpu_cache(&mut self) {
        let now = self.tick;
        let keys: Vec<Key> = self.scene.keys().copied().collect();
        let mut total = 0usize;
        for k in &keys {
            if self.is_visible(k) {
                self.last_used.insert(*k, now);
            }
            total += self.scene[k].quads;
        }
        let budget = GPU_QUADS[self.game.quality.min(2)];
        if total <= budget {
            return;
        }
        let mut cand: Vec<(u64, Key)> = keys
            .iter()
            .filter(|k| !self.is_visible(k))
            .map(|k| (self.last_used.get(k).copied().unwrap_or(0), *k))
            .collect();
        cand.sort_by_key(|c| c.0);
        for (_, k) in cand {
            if total <= budget {
                break;
            }
            total = total.saturating_sub(self.scene.get(&k).map_or(0, |m| m.quads));
            self.last_used.remove(&k);
            self.streamer.loaded.remove(&k);
            self.drop_mesh(&k);
        }
    }

    pub fn cached_meshes(&self) -> usize {
        self.scene.len()
    }

    fn loading_progress(&self) -> f32 {
        let (pcx, pcz) = ((self.game.player.pos[0] / 16.0).floor() as i32, (self.game.player.pos[2] / 16.0).floor() as i32);
        let mut have = 0;
        let mut total = 0;
        for dz in -3..=3 {
            for dx in -3..=3 {
                total += 1;
                if self.scene.contains_key(&Key::Col(pcx + dx, pcz + dz)) {
                    have += 1;
                }
            }
        }
        have as f32 / total as f32
    }

    /// Mantiq va oqim (chizmasdan). Testlarda tez yuklash uchun alohida.
    pub fn step(&mut self, w: i32, h: i32, dt: f32) {
        self.game.resize(w as f32, h as f32);
        if dt > 0.0 {
            self.game.fps = if self.game.fps == 0.0 { 1.0 / dt } else { self.game.fps * 0.92 + 0.08 / dt };
        }
        self.update_streaming(dt);
        if self.game.loading < 1.0 {
            let p = self.loading_progress();
            self.game.loading = if p > 0.95 || self.started.elapsed().as_secs() > 25 { 1.0 } else { p.min(0.99) };
        }
        let ready = self.game.loading >= 1.0;
        self.game.update(dt, ready);
        self.since_save += dt;
        if self.since_save > 30.0 {
            self.save();
        }
    }

    /// Hozirgi holatni ekranga chizadi.
    pub fn draw(&mut self, w: i32, h: i32) {
        let ready = self.game.loading >= 1.0;
        let sky_state = sky::state(self.game.time);
        let fog = self.view_dist();
        let eye = self.game.player.eye();
        let view = View {
            pos: eye,
            yaw: self.game.player.yaw,
            pitch: self.game.player.pitch,
            fov: self.fov,
            w,
            h,
            far: fog * 1.15,
        };
        let meshes: Vec<&GpuMesh> = self
            .scene
            .iter()
            .filter(|(k, m)| !m.is_empty() && self.is_visible(k))
            .map(|(_, m)| m)
            .collect();
        let hl = if self.game.mode == Mode::Play && ready {
            self.game.target.map(|t| t.pos)
        } else {
            None
        };
        self.stats = self.renderer.draw_scene(&view, &sky_state, fog, &meshes, hl);
        let layout = Layout::new(w as f32, h as f32);
        let state = self.game.ui_state();
        let mut hud = Hud::new(&self.atlas);
        ui::draw(&mut hud, &layout, &state);
        self.renderer.draw_hud(&hud, w, h);
    }

    /// Bitta kadr: mantiq + oqim + chizish.
    pub fn frame(&mut self, w: i32, h: i32, dt: f32) {
        self.step(w, h, dt);
        self.draw(w, h);
    }

    pub fn read_pixels(&self, w: i32, h: i32) -> Vec<u8> {
        self.renderer.read_pixels(w, h)
    }
}
