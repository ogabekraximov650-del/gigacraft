//! O'yinchi: harakat, sakrash, uchish, suzish va bloklar bilan to'qnashuv. 1 blok = 25 sm, o'yinchi bo'yi 7 blok (1.75 m).
use crate::blocks::{solid, WATER};
use crate::world::World;

/// Yarim kenglik (blok): 2 blok = 50 sm.
pub const HALF_W: f64 = 1.0;
/// Bo'y (blok): 7 blok = 1.75 m.
pub const HEIGHT: f64 = 7.0;
/// Ko'z balandligi oyoqdan.
pub const EYE: f64 = 6.4;
pub const WALK: f32 = 17.2; // 4.3 m/s
pub const GRAVITY: f32 = 128.0;
pub const JUMP_V: f32 = 36.0; // ~5 blok = 1.25 m
pub const STEP_UP: f64 = 2.0; // 50 sm gacha pog'onaga o'zi chiqadi
/// Uchish tezligi ko'paytirgichlari (1x, 3x, 10x, 30x). 0-darajadan boshqasida devorlardan o'tadi.
pub const FLY_MULT: [f32; 4] = [1.0, 3.0, 10.0, 30.0];
pub const FLY_BASE: f32 = 44.0;

#[derive(Clone, Copy, Default)]
pub struct Input {
    /// (yon, oldinga) — joystik, -1..1
    pub mv: [f32; 2],
    pub jump: bool,
    pub down: bool,
}

#[derive(Clone)]
pub struct Player {
    pub pos: [f64; 3],
    pub vel: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub flying: bool,
    pub fly_level: usize,
    pub in_water: bool,
}

impl Player {
    pub fn new(pos: [f64; 3]) -> Player {
        Player {
            pos,
            vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            flying: false,
            fly_level: 0,
            in_water: false,
        }
    }

    pub fn eye(&self) -> [f64; 3] {
        [self.pos[0], self.pos[1] + EYE, self.pos[2]]
    }

    pub fn look(&mut self, dx: f32, dy: f32, sens: f32) {
        self.yaw -= dx * sens;
        self.pitch = (self.pitch - dy * sens).clamp(-1.55, 1.55);
    }

    pub fn ghost(&self) -> bool {
        self.flying && self.fly_level > 0
    }

    pub fn collides(&self, w: &World, p: [f64; 3]) -> bool {
        let (x0, x1) = ((p[0] - HALF_W).floor() as i64, (p[0] + HALF_W - 1e-6).floor() as i64);
        let (y0, y1) = (p[1].floor() as i64, (p[1] + HEIGHT - 1e-6).floor() as i64);
        let (z0, z1) = ((p[2] - HALF_W).floor() as i64, (p[2] + HALF_W - 1e-6).floor() as i64);
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    if solid(w.block(x, y, z)) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Bitta o'q bo'yicha siljish (kichik qadamlar bilan, devordan o'tib ketmasin).
    fn move_axis(&mut self, w: &World, axis: usize, delta: f64) {
        if delta == 0.0 {
            return;
        }
        let steps = (delta.abs() / 0.5).ceil().max(1.0) as usize;
        let d = delta / steps as f64;
        for _ in 0..steps {
            let mut np = self.pos;
            np[axis] += d;
            if !self.collides(w, np) {
                self.pos = np;
                continue;
            }
            // Pog'onaga o'zi chiqish
            if axis != 1 && (self.on_ground || self.in_water) && !self.flying {
                let mut up = 1.0;
                let mut done = false;
                while up <= STEP_UP + 1e-9 {
                    let mut t = np;
                    t[1] += up;
                    if !self.collides(w, t) {
                        self.pos = t;
                        done = true;
                        break;
                    }
                    up += 1.0;
                }
                if done {
                    continue;
                }
            }
            // To'qnashuv nuqtasigacha aniq yaqinlashamiz
            let (mut lo, mut hi) = (0.0f64, d);
            for _ in 0..10 {
                let mid = (lo + hi) * 0.5;
                let mut t = self.pos;
                t[axis] += mid;
                if self.collides(w, t) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            self.pos[axis] += lo;
            if axis == 1 && d < 0.0 {
                self.on_ground = true;
            }
            self.vel[axis] = 0.0;
            return;
        }
    }

    pub fn update(&mut self, w: &World, inp: &Input, dt: f32) {
        let dt = dt.min(0.05);
        let (fx, fz) = (-self.yaw.sin(), -self.yaw.cos());
        let (rx, rz) = (self.yaw.cos(), -self.yaw.sin());
        let (sx, sy) = (inp.mv[0], inp.mv[1]);
        let head = [self.pos[0].floor() as i64, (self.pos[1] + 1.0).floor() as i64, self.pos[2].floor() as i64];
        self.in_water = w.block(head[0], head[1], head[2]) == WATER;

        if self.flying {
            let sp = FLY_BASE * FLY_MULT[self.fly_level.min(3)];
            let mut v = [(fx * sy + rx * sx) * sp, 0.0, (fz * sy + rz * sx) * sp];
            if inp.jump {
                v[1] = sp * 0.8;
            } else if inp.down {
                v[1] = -sp * 0.8;
            }
            self.vel = v;
            let (dx, dy, dz) = (v[0] as f64 * dt as f64, v[1] as f64 * dt as f64, v[2] as f64 * dt as f64);
            if self.ghost() {
                self.pos[0] += dx;
                self.pos[1] += dy;
                self.pos[2] += dz;
            } else {
                self.move_axis(w, 0, dx);
                self.move_axis(w, 2, dz);
                self.move_axis(w, 1, dy);
            }
            self.on_ground = false;
            return;
        }

        let speed = if self.in_water { WALK * 0.55 } else { WALK };
        let target = [(fx * sy + rx * sx) * speed, (fz * sy + rz * sx) * speed];
        let k = if self.on_ground || self.in_water { 14.0 } else { 3.5 };
        let a = (k * dt).min(1.0);
        self.vel[0] += (target[0] - self.vel[0]) * a;
        self.vel[2] += (target[1] - self.vel[2]) * a;

        if self.in_water {
            self.vel[1] -= GRAVITY * 0.25 * dt;
            self.vel[1] *= 1.0 - (2.5 * dt).min(0.5);
            if inp.jump {
                self.vel[1] = 22.0;
            } else if inp.down {
                self.vel[1] = -22.0;
            }
        } else {
            self.vel[1] = (self.vel[1] - GRAVITY * dt).max(-220.0);
            if inp.jump && self.on_ground {
                self.vel[1] = JUMP_V;
            }
        }
        self.on_ground = false;
        let (dx, dy, dz) = (
            self.vel[0] as f64 * dt as f64,
            self.vel[1] as f64 * dt as f64,
            self.vel[2] as f64 * dt as f64,
        );
        self.move_axis(w, 1, dy);
        self.move_axis(w, 0, dx);
        self.move_axis(w, 2, dz);
        // Yerga tegib turishni aniqlash (bo'sh joyda harakatsiz bo'lsa ham)
        if !self.on_ground {
            let mut t = self.pos;
            t[1] -= 0.05;
            if self.vel[1] <= 0.0 && self.collides(w, t) {
                self.on_ground = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::STONE;

    /// y=8999 balandlikda 60x60 tosh pol (havoda): tabiiy dunyoga bog'liq emas.
    fn world_with_floor() -> (World, f64) {
        let w = World::new(1);
        for x in -30..30 {
            for z in -30..30 {
                w.set_block(x, 8999, z, STONE);
            }
        }
        (w, 9000.0)
    }

    fn run(p: &mut Player, w: &World, inp: &Input, secs: f32) {
        let n = (secs / 0.016) as usize;
        for _ in 0..n {
            p.update(w, inp, 0.016);
        }
    }

    #[test]
    fn tushadi_va_polga_qo_nadi() {
        let (w, fy) = world_with_floor();
        let mut p = Player::new([0.5, fy + 20.0, 0.5]);
        run(&mut p, &w, &Input::default(), 1.5);
        assert!(p.on_ground);
        assert!((p.pos[1] - fy).abs() < 0.05, "y={}", p.pos[1]);
    }

    #[test]
    fn sakrash_balandligi_besh_blok() {
        let (w, fy) = world_with_floor();
        let mut p = Player::new([0.5, fy, 0.5]);
        run(&mut p, &w, &Input::default(), 0.3);
        assert!(p.on_ground);
        let inp = Input { jump: true, ..Default::default() };
        let mut maxy = fy;
        for _ in 0..80 {
            p.update(&w, &inp, 0.016);
            maxy = maxy.max(p.pos[1]);
        }
        let h = maxy - fy;
        assert!(h > 4.3 && h < 5.8, "sakrash {h} blok");
    }

    #[test]
    fn yurish_tezligi_va_devor() {
        let (w, fy) = world_with_floor();
        let mut p = Player::new([0.0, fy, 0.0]);
        run(&mut p, &w, &Input::default(), 0.3);
        // oldinga (-z) yurish: 1 soniyada ~17 blok
        let z0 = p.pos[2];
        run(&mut p, &w, &Input { mv: [0.0, 1.0], ..Default::default() }, 1.0);
        let d = z0 - p.pos[2];
        assert!(d > 14.0 && d < 19.0, "yurdi {d}");
        // 5 blok balandlikdagi devor (o'tib bo'lmaydi)
        for y in 9000..9005 {
            for x in -30..30 {
                w.set_block(x, y, -25, STONE);
            }
        }
        run(&mut p, &w, &Input { mv: [0.0, 1.0], ..Default::default() }, 3.0);
        assert!(p.pos[2] > -23.05, "devordan o'tib ketdi: z={}", p.pos[2]);
    }

    #[test]
    fn ikki_blokli_pogonaga_chiqadi() {
        let (w, fy) = world_with_floor();
        for y in 9000..9002 {
            for x in -30..30 {
                for z in -20..-10 {
                    w.set_block(x, y, z, STONE);
                }
            }
        }
        let mut p = Player::new([0.0, fy, 0.0]);
        run(&mut p, &w, &Input { mv: [0.0, 1.0], ..Default::default() }, 2.0);
        assert!(p.pos[1] > fy + 1.5, "pog'onaga chiqmadi y={}", p.pos[1]);
    }

    #[test]
    fn uchish_va_ghost() {
        let (w, fy) = world_with_floor();
        let mut p = Player::new([0.0, fy + 10.0, 0.0]);
        p.flying = true;
        run(&mut p, &w, &Input { jump: true, ..Default::default() }, 1.0);
        assert!(p.pos[1] > fy + 30.0);
        p.fly_level = 2;
        assert!(p.ghost());
        let z0 = p.pos[2];
        run(&mut p, &w, &Input { mv: [0.0, 1.0], ..Default::default() }, 1.0);
        assert!(z0 - p.pos[2] > 300.0, "tez uchish {}", z0 - p.pos[2]);
    }

    #[test]
    fn suvda_botmaydi_va_suzadi() {
        let w = World::new(1);
        let y0 = 9000;
        for x in -10..10 {
            for z in -10..10 {
                for y in y0..y0 + 30 {
                    w.set_block(x, y, z, WATER);
                }
                w.set_block(x, y0 - 1, z, STONE);
            }
        }
        let mut p = Player::new([0.5, y0 as f64 + 20.0, 0.5]);
        run(&mut p, &w, &Input::default(), 3.0);
        assert!(p.on_ground || p.pos[1] < y0 as f64 + 2.0);
        run(&mut p, &w, &Input { jump: true, ..Default::default() }, 1.5);
        assert!(p.pos[1] > y0 as f64 + 10.0, "suzib chiqmadi y={}", p.pos[1]);
    }

    #[test]
    fn qarash_burchagi_cheklanadi() {
        let mut p = Player::new([0.0; 3]);
        p.look(0.0, -100000.0, 0.01);
        assert!(p.pitch <= 1.55);
        p.look(0.0, 100000.0, 0.01);
        assert!(p.pitch >= -1.55);
    }
}
