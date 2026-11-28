//! O'yin mantig'i (GL siz): teginish boshqaruvi, o'yinchi, blok qo'yish/buzish, pauza va sozlamalar, saqlash.
use crate::blocks::*;
use crate::gen::SEA;
use crate::math::{forward, v3};
use crate::player::{Input, Player, FLY_MULT};
use crate::ray::{raycast, Hit};
use crate::sky::{self, DAY_SECS};
use crate::ui::*;
use crate::world::{World, CP};
use std::sync::Arc;

/// Blok qo'yish/buzish masofasi (blok): 28 blok = 7 m.
pub const REACH: f32 = 28.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Joy { c: (f32, f32), k: (f32, f32) },
    Look,
    Btn(Btn),
}

#[derive(Clone, Copy, Debug)]
pub struct Touch {
    pub id: i32,
    pub role: Role,
    pub last: (f32, f32),
}

pub struct Game {
    pub world: Arc<World>,
    pub player: Player,
    pub hotbar: [u8; 9],
    pub sel: usize,
    pub mode: Mode,
    pub time: f32,
    pub quality: usize,
    pub sens: f32,
    pub w: f32,
    pub h: f32,
    pub touches: Vec<Touch>,
    pub target: Option<Hit>,
    pub dirty: Vec<CP>,
    pub toast: Option<(String, f32)>,
    pub fps: f32,
    pub loading: f32,
    act_t: f32,
}

/// O'yin sessiyalari orasida saqlanadigan holat.
pub struct Saved {
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub flying: bool,
    pub hotbar: [u8; 9],
    pub sel: usize,
    pub time: f32,
    pub quality: usize,
    pub sens: f32,
}

/// Dengizdan va tog'dan uzoq, o't qoplagan joyni qidiradi (spiral bo'ylab).
pub fn find_spawn(world: &World) -> [f64; 3] {
    let g = &world.gen;
    for ring in 0..120i64 {
        let n = (ring * 6).max(1);
        for k in 0..n {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            let (x, z) = ((a.cos() * ring as f64 * 48.0) as i64, (a.sin() * ring as f64 * 48.0) as i64);
            let h = g.height(x, z);
            if h > SEA + 4 && h < SEA + 160 && g.surface(x, z, h) == GRASS {
                let mut p = [x as f64 + 0.5, h as f64 + 1.0, z as f64 + 0.5];
                let pl = Player::new(p);
                let mut tries = 0;
                while pl.collides(world, p) && tries < 120 {
                    p[1] += 1.0;
                    tries += 1;
                }
                return p;
            }
        }
    }
    [0.5, SEA as f64 + 80.0, 0.5]
}

impl Game {
    pub fn new(world: Arc<World>, saved: Option<Saved>) -> Game {
        let spawn = find_spawn(&world);
        let mut g = Game {
            world,
            player: Player::new(spawn),
            hotbar: [GRASS, DIRT, STONE, SAND, LOG, LEAF, PLANK, WHITE, CRYSTAL],
            sel: 0,
            mode: Mode::Play,
            time: sky::PHASE_DAY,
            quality: 1,
            sens: 1.0,
            w: 1920.0,
            h: 1080.0,
            touches: Vec::new(),
            target: None,
            dirty: Vec::new(),
            toast: None,
            fps: 0.0,
            loading: 0.0,
            act_t: 0.0,
        };
        if let Some(s) = saved {
            g.player.pos = s.pos;
            g.player.yaw = s.yaw;
            g.player.pitch = s.pitch;
            g.player.flying = s.flying;
            g.hotbar = s.hotbar;
            g.sel = s.sel.min(8);
            g.time = s.time;
            g.quality = s.quality.min(2);
            g.sens = s.sens.clamp(0.4, 2.5);
        }
        g
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        self.w = w;
        self.h = h;
    }

    fn layout(&self) -> Layout {
        Layout::new(self.w, self.h)
    }

    pub fn say(&mut self, s: &str) {
        self.toast = Some((s.to_string(), 2.2));
    }

    fn has(&self, f: impl Fn(&Role) -> bool) -> bool {
        self.touches.iter().any(|t| f(&t.role))
    }

    fn held(&self, b: Btn) -> bool {
        self.has(|r| *r == Role::Btn(b))
    }

    pub fn touch_down(&mut self, id: i32, x: f32, y: f32) {
        let l = self.layout();
        match self.mode {
            Mode::Pause => {
                if let Some(a) = l.pause_at(x, y) {
                    self.pause_action(a);
                }
            }
            Mode::Inv => {
                let c = l.inv_close();
                let (px, py, pw, ph) = l.inv_panel();
                if c.hit(x, y) || x < px || x > px + pw || y < py || y > py + ph {
                    self.mode = Mode::Play;
                } else if let Some(i) = l.inv_at(x, y) {
                    self.hotbar[self.sel] = PLACEABLE[i];
                    self.mode = Mode::Play;
                }
            }
            Mode::Play => {
                if let Some(b) = l.button_at(x, y, self.player.flying) {
                    match b {
                        Btn::Pause => self.mode = Mode::Pause,
                        Btn::Inv => self.mode = Mode::Inv,
                        Btn::Fly => {
                            self.player.flying = !self.player.flying;
                            self.player.vel = [0.0; 3];
                            let t = if self.player.flying { "UCHISH YOQILDI" } else { "UCHISH O'CHIRILDI" };
                            self.say(t);
                        }
                        Btn::Speed => {
                            self.player.fly_level = (self.player.fly_level + 1) % FLY_MULT.len();
                        }
                        Btn::Break | Btn::Place => {
                            self.touches.push(Touch { id, role: Role::Btn(b), last: (x, y) });
                            if b == Btn::Break {
                                self.break_block();
                            } else {
                                self.place_block();
                            }
                            self.act_t = 0.32;
                        }
                        _ => self.touches.push(Touch { id, role: Role::Btn(b), last: (x, y) }),
                    }
                } else if let Some(i) = l.slot_at(x, y) {
                    if i == self.sel {
                        self.mode = Mode::Inv;
                    }
                    self.sel = i;
                } else if x < self.w * 0.45 && y > self.h * 0.15 && !self.has(|r| matches!(r, Role::Joy { .. })) {
                    self.touches.push(Touch { id, role: Role::Joy { c: (x, y), k: (x, y) }, last: (x, y) });
                } else if !self.has(|r| *r == Role::Look) {
                    self.touches.push(Touch { id, role: Role::Look, last: (x, y) });
                }
            }
        }
    }

    pub fn touch_move(&mut self, id: i32, x: f32, y: f32) {
        let r = self.layout().joy_r;
        let sens = 3.2 / self.h * self.sens;
        let mut look = (0.0, 0.0);
        for t in self.touches.iter_mut().filter(|t| t.id == id) {
            match &mut t.role {
                Role::Joy { c, k } => {
                    let (dx, dy) = (x - c.0, y - c.1);
                    let d = (dx * dx + dy * dy).sqrt();
                    let f = if d > r { r / d } else { 1.0 };
                    *k = (c.0 + dx * f, c.1 + dy * f);
                }
                Role::Look => look = (x - t.last.0, y - t.last.1),
                Role::Btn(_) => {}
            }
            t.last = (x, y);
        }
        if look != (0.0, 0.0) && self.mode == Mode::Play {
            self.player.look(look.0, look.1, sens);
        }
    }

    pub fn touch_up(&mut self, id: i32) {
        self.touches.retain(|t| t.id != id);
    }

    pub fn touch_cancel_all(&mut self) {
        self.touches.clear();
    }

    pub fn pause_action(&mut self, a: PauseAct) {
        match a {
            PauseAct::Resume => self.mode = Mode::Play,
            PauseAct::Quality => self.quality = (self.quality + 1) % 3,
            PauseAct::Day => self.time = sky::PHASE_DAY,
            PauseAct::Sunset => self.time = sky::PHASE_SUNSET,
            PauseAct::Night => self.time = sky::PHASE_NIGHT,
            PauseAct::SensDown => self.sens = ((self.sens - 0.2) * 10.0).round() / 10.0,
            PauseAct::SensUp => self.sens = ((self.sens + 0.2) * 10.0).round() / 10.0,
        }
        self.sens = self.sens.clamp(0.4, 2.5);
    }

    pub fn eye_dir(&self) -> crate::math::V3 {
        forward(self.player.yaw, self.player.pitch)
    }

    fn aim(&mut self) {
        self.target = raycast(&self.world, self.player.eye(), self.eye_dir(), REACH);
    }

    pub fn break_block(&mut self) {
        self.aim();
        if let Some(h) = self.target {
            let d = self.world.set_block(h.pos[0], h.pos[1], h.pos[2], AIR);
            self.dirty.extend(d);
            self.aim();
        }
    }

    pub fn place_block(&mut self) {
        let b = self.hotbar[self.sel];
        if b == AIR {
            return;
        }
        self.aim();
        let Some(h) = self.target else { return };
        let p = [h.pos[0] + h.face[0], h.pos[1] + h.face[1], h.pos[2] + h.face[2]];
        // O'yinchi ichiga blok qo'ymaymiz
        let pp = self.player.pos;
        let (hw, ht) = (crate::player::HALF_W, crate::player::HEIGHT);
        let overlap = (p[0] as f64) < pp[0] + hw
            && (p[0] as f64 + 1.0) > pp[0] - hw
            && (p[1] as f64) < pp[1] + ht
            && (p[1] as f64 + 1.0) > pp[1]
            && (p[2] as f64) < pp[2] + hw
            && (p[2] as f64 + 1.0) > pp[2] - hw;
        if overlap && !self.player.ghost() {
            return;
        }
        let d = self.world.set_block(p[0], p[1], p[2], b);
        self.dirty.extend(d);
        self.aim();
    }

    pub fn update(&mut self, dt: f32, ready: bool) {
        self.toast = match self.toast.take() {
            Some((t, left)) if left - dt > 0.0 => Some((t, left - dt)),
            _ => None,
        };
        if self.mode != Mode::Play || !ready {
            return;
        }
        self.time = (self.time + dt / DAY_SECS).fract();
        let r = self.layout().joy_r;
        let mut mv = [0.0f32, 0.0];
        for t in &self.touches {
            if let Role::Joy { c, k } = t.role {
                let (dx, dy) = ((k.0 - c.0) / r, (k.1 - c.1) / r);
                let d = (dx * dx + dy * dy).sqrt();
                if d > 0.12 {
                    let f = ((d - 0.12) / 0.88).min(1.0) / d;
                    mv = [dx * f, -dy * f];
                }
            }
        }
        let inp = Input {
            mv,
            jump: self.held(Btn::Jump),
            down: self.held(Btn::Down),
        };
        let w = self.world.clone();
        self.player.update(&w, &inp, dt);
        self.aim();
        self.act_t -= dt;
        if self.act_t <= 0.0 {
            if self.held(Btn::Break) {
                self.break_block();
                self.act_t = 0.18;
            } else if self.held(Btn::Place) {
                self.place_block();
                self.act_t = 0.25;
            }
        }
    }

    pub fn ui_state(&self) -> UiState {
        let l = self.layout();
        let _ = &l;
        let joy = self.touches.iter().find_map(|t| match t.role {
            Role::Joy { c, k } => Some((c, k)),
            _ => None,
        });
        let down: Vec<Btn> = self
            .touches
            .iter()
            .filter_map(|t| match t.role {
                Role::Btn(b) => Some(b),
                _ => None,
            })
            .collect();
        let p = self.player.pos;
        let eye = self.player.eye();
        let underwater = self.world.block(eye[0].floor() as i64, eye[1].floor() as i64, eye[2].floor() as i64) == WATER;
        UiState {
            mode: self.mode,
            hotbar: self.hotbar,
            sel: self.sel,
            flying: self.player.flying,
            fly_level: self.player.fly_level,
            joy,
            down,
            info: format!("X {:.0}  Y {:.0}  Z {:.0} M  |  {:.0} FPS", p[0] / 4.0, p[1] / 4.0, p[2] / 4.0, self.fps),
            fps: self.fps,
            quality: self.quality,
            sens: self.sens,
            loading: self.loading,
            toast: self.toast.as_ref().map(|t| t.0.clone()),
            underwater,
        }
    }

    pub fn saved(&self) -> Saved {
        Saved {
            pos: self.player.pos,
            yaw: self.player.yaw,
            pitch: self.player.pitch,
            flying: self.player.flying,
            hotbar: self.hotbar,
            sel: self.sel,
            time: self.time,
            quality: self.quality,
            sens: self.sens,
        }
    }

    pub fn eye_vec(&self) -> crate::math::V3 {
        let e = self.player.eye();
        v3(e[0] as f32, e[1] as f32, e[2] as f32)
    }
}

/// Saqlash fayli: sarlavha + o'yinchi holati + tahrirlar.
pub fn encode_save(s: &Saved, edits: &[u8]) -> Vec<u8> {
    let mut o = b"GCS1".to_vec();
    for v in s.pos {
        o.extend_from_slice(&v.to_le_bytes());
    }
    o.extend_from_slice(&s.yaw.to_le_bytes());
    o.extend_from_slice(&s.pitch.to_le_bytes());
    o.push(s.flying as u8);
    o.extend_from_slice(&s.hotbar);
    o.push(s.sel as u8);
    o.extend_from_slice(&s.time.to_le_bytes());
    o.push(s.quality as u8);
    o.extend_from_slice(&s.sens.to_le_bytes());
    o.extend_from_slice(&(edits.len() as u32).to_le_bytes());
    o.extend_from_slice(edits);
    o
}

pub fn decode_save(d: &[u8]) -> Option<(Saved, &[u8])> {
    if d.len() < 4 + 24 + 8 + 1 + 9 + 1 + 4 + 1 + 4 + 4 || &d[0..4] != b"GCS1" {
        return None;
    }
    let f64_at = |o: usize| f64::from_le_bytes(d[o..o + 8].try_into().unwrap());
    let f32_at = |o: usize| f32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let mut o = 4;
    let pos = [f64_at(o), f64_at(o + 8), f64_at(o + 16)];
    o += 24;
    let (yaw, pitch) = (f32_at(o), f32_at(o + 4));
    o += 8;
    let flying = d[o] != 0;
    o += 1;
    let mut hotbar = [0u8; 9];
    hotbar.copy_from_slice(&d[o..o + 9]);
    o += 9;
    let sel = d[o] as usize;
    o += 1;
    let time = f32_at(o);
    o += 4;
    let quality = d[o] as usize;
    o += 1;
    let sens = f32_at(o);
    o += 4;
    let n = u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize;
    o += 4;
    let edits = d.get(o..o + n)?;
    if pos.iter().any(|v| !v.is_finite()) || !yaw.is_finite() || !pitch.is_finite() || !time.is_finite() || !sens.is_finite() {
        return None;
    }
    if hotbar.iter().any(|&b| b >= COUNT) {
        return None;
    }
    Some((Saved { pos, yaw, pitch, flying, hotbar, sel, time, quality, sens }, edits))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Havodagi tosh pol ustida o'yin: tabiiy dunyoga bog'liq emas.
    fn game_on_floor() -> Game {
        let w = Arc::new(World::new(1));
        for x in -40..40 {
            for z in -40..40 {
                for y in 8990..9000 {
                    w.set_block(x, y, z, STONE);
                }
            }
        }
        let mut g = Game::new(w, None);
        g.resize(2400.0, 1080.0);
        g.player.pos = [0.5, 9000.0, 0.5];
        g.player.pitch = -0.9; // pastga, polga qarab
        g.dirty.clear();
        g
    }

    #[test]
    fn qo_yish_va_buzish_tugmalari() {
        let mut g = game_on_floor();
        g.update(0.016, true);
        assert!(g.target.is_some(), "pol ko'rinmayapti");
        let t = g.target.unwrap();
        let l = Layout::new(2400.0, 1080.0);
        // QO'YISH
        g.hotbar[0] = CRYSTAL;
        g.sel = 0;
        g.touch_down(1, l.place.cx, l.place.cy);
        let above = [t.pos[0] + t.face[0], t.pos[1] + t.face[1], t.pos[2] + t.face[2]];
        assert_eq!(g.world.block(above[0], above[1], above[2]), CRYSTAL);
        assert!(!g.dirty.is_empty());
        g.touch_up(1);
        // BUZISH: endi nur kristallga uradi
        g.update(0.016, true);
        g.touch_down(2, l.brk.cx, l.brk.cy);
        assert_eq!(g.world.block(above[0], above[1], above[2]), AIR);
        g.touch_up(2);
    }

    #[test]
    fn ushlab_turib_takroriy_buzish() {
        let mut g = game_on_floor();
        g.player.pitch = -1.2;
        let l = Layout::new(2400.0, 1080.0);
        g.update(0.016, true);
        g.touch_down(1, l.brk.cx, l.brk.cy);
        let mut n = 0;
        for _ in 0..120 {
            g.update(0.016, true);
            n = g.dirty.len();
        }
        assert!(n >= 6, "takroriy buzish ishlamadi: {n}");
    }

    #[test]
    fn joystik_harakatlantiradi() {
        let mut g = game_on_floor();
        g.player.pitch = 0.0;
        g.update(0.016, true);
        let z0 = g.player.pos[2];
        g.touch_down(5, 300.0, 800.0);
        g.touch_move(5, 300.0, 800.0 - 150.0);
        for _ in 0..60 {
            g.update(0.016, true);
        }
        assert!(g.player.pos[2] < z0 - 8.0, "oldinga yurmadi: {} -> {}", z0, g.player.pos[2]);
        g.touch_up(5);
        assert!(g.touches.is_empty());
    }

    #[test]
    fn qarash_surish_yaw_ni_ozgartiradi() {
        let mut g = game_on_floor();
        let yaw = g.player.yaw;
        g.touch_down(7, 1700.0, 400.0);
        g.touch_move(7, 1500.0, 400.0);
        assert!(g.player.yaw > yaw, "chapga surilsa yaw oshishi kerak");
        g.touch_up(7);
    }

    #[test]
    fn ikki_barmoq_bir_vaqtda() {
        let mut g = game_on_floor();
        g.touch_down(1, 300.0, 800.0);
        g.touch_down(2, 1700.0, 400.0);
        assert_eq!(g.touches.len(), 2);
        assert!(matches!(g.touches[0].role, Role::Joy { .. }));
        assert_eq!(g.touches[1].role, Role::Look);
        // uchinchi barmoq chap tomonda: joystik band, shuning uchun qarash (u ham band) — yo'q qilinadi
        g.touch_down(3, 200.0, 700.0);
        assert_eq!(g.touches.len(), 2);
    }

    #[test]
    fn pauza_va_blok_tanlash() {
        let mut g = game_on_floor();
        let l = Layout::new(2400.0, 1080.0);
        g.touch_down(1, l.pause.cx, l.pause.cy);
        assert_eq!(g.mode, Mode::Pause);
        g.touch_up(1);
        let q0 = g.quality;
        let (x, y, w, h) = l.pause_btn(PauseAct::Quality);
        g.touch_down(1, x + w / 2.0, y + h / 2.0);
        assert_eq!(g.quality, (q0 + 1) % 3);
        let (x, y, w, h) = l.pause_btn(PauseAct::Night);
        g.touch_down(1, x + w / 2.0, y + h / 2.0);
        assert_eq!(g.time, sky::PHASE_NIGHT);
        let (x, y, w, h) = l.pause_btn(PauseAct::Resume);
        g.touch_down(1, x + w / 2.0, y + h / 2.0);
        assert_eq!(g.mode, Mode::Play);
        // Blok oynasi
        g.touch_down(1, l.inv.cx, l.inv.cy);
        assert_eq!(g.mode, Mode::Inv);
        let (x, y, w, h) = l.inv_card(3);
        g.touch_down(1, x + w / 2.0, y + h / 2.0);
        assert_eq!(g.mode, Mode::Play);
        assert_eq!(g.hotbar[g.sel], PLACEABLE[3]);
    }

    #[test]
    fn hotbar_tanlash_va_uchish_tugmasi() {
        let mut g = game_on_floor();
        let l = Layout::new(2400.0, 1080.0);
        let (x, y, w, _) = l.slot_rect(4);
        g.touch_down(1, x + w / 2.0, y + w / 2.0);
        assert_eq!(g.sel, 4);
        g.touch_down(1, l.fly.cx, l.fly.cy);
        assert!(g.player.flying);
        g.touch_down(1, l.speed.cx, l.speed.cy);
        assert_eq!(g.player.fly_level, 1);
        g.touch_down(1, l.fly.cx, l.fly.cy);
        assert!(!g.player.flying);
    }

    #[test]
    fn o_yinchi_ichiga_blok_qoyilmaydi() {
        let mut g = game_on_floor();
        g.player.pitch = -1.5; // to'g'ri pastga: o'z oyog'i ostiga
        g.player.pos = [0.5, 9000.0, 0.5];
        g.update(0.016, true);
        g.hotbar[0] = STONE;
        g.sel = 0;
        let before = g.world.block(0, 9000, 0);
        g.place_block();
        assert_eq!(g.world.block(0, 9000, 0), before, "o'yinchi ichiga blok qo'yildi");
    }

    #[test]
    fn saqlash_aylanadi() {
        let g = game_on_floor();
        let mut s = g.saved();
        s.pos = [123.5, 456.0, -789.25];
        s.hotbar = [3, 4, 5, 6, 7, 8, 10, 11, 12];
        let bytes = encode_save(&s, b"abc");
        let (s2, e) = decode_save(&bytes).unwrap();
        assert_eq!(s2.pos, s.pos);
        assert_eq!(s2.hotbar, s.hotbar);
        assert_eq!(e, b"abc");
        assert!(decode_save(&bytes[..10]).is_none());
        assert!(decode_save(b"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx").is_none());
    }

    #[test]
    fn boshlanish_joyi_yer_ustida() {
        let w = Arc::new(World::new(42));
        let g = Game::new(w.clone(), None);
        let p = g.player.pos;
        assert!(!g.player.collides(&w, p), "devor ichida tug'ildi");
        let h = w.gen.height(p[0].floor() as i64, p[2].floor() as i64);
        assert!(p[1] >= h as f64 + 1.0 - 1e-6);
    }
}
