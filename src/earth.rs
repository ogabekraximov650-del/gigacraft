//! Haqiqiy Yer xaritasi: balandlik (ETOPO5, ~28 km kataklar) va o'simlik/iqlim turlari (Natural Earth I rangidan).
//! `assets/earth.bin`: "EARTH1", kenglik/balandlik (u16 x2), balandlik (i16, metr) va tur (u8) massivlari.
use crate::math::D3;
use std::sync::OnceLock;

pub const WATER: u8 = 0;
pub const FOREST: u8 = 1;
pub const GRASS: u8 = 2;
pub const SAVANNA: u8 = 3;
pub const DESERT: u8 = 4;
pub const TUNDRA: u8 = 5;
pub const ICE: u8 = 6;

const DATA: &[u8] = include_bytes!("../assets/earth.bin");

pub struct Earth {
    w: usize,
    h: usize,
    elev: &'static [u8],
    bio: &'static [u8],
}

pub fn get() -> &'static Earth {
    static E: OnceLock<Earth> = OnceLock::new();
    E.get_or_init(|| {
        assert!(&DATA[0..6] == b"EARTH1", "earth.bin noto'g'ri");
        let w = u16::from_le_bytes([DATA[6], DATA[7]]) as usize;
        let h = u16::from_le_bytes([DATA[8], DATA[9]]) as usize;
        let eo = 10;
        let bo = eo + w * h * 2;
        Earth { w, h, elev: &DATA[eo..bo], bio: &DATA[bo..bo + w * h] }
    })
}

/// Kenglik/uzunlik (daraja) -> birlik yo'nalish. Shimoliy qutb = +Y, 0° uzunlik = +X, sharqqa = -Z.
pub fn latlon_dir(lat: f64, lon: f64) -> D3 {
    let (la, lo) = (lat.to_radians(), lon.to_radians());
    [la.cos() * lo.cos(), la.sin(), -la.cos() * lo.sin()]
}

/// Yo'nalish -> (kenglik, uzunlik) daraja, uzunlik [0, 360).
pub fn lat_lon(d: D3) -> (f64, f64) {
    let lat = d[1].clamp(-1.0, 1.0).asin().to_degrees();
    let lon = (-d[2]).atan2(d[0]).to_degrees();
    (lat, lon.rem_euclid(360.0))
}

impl Earth {
    fn e(&self, x: usize, y: usize) -> f32 {
        let i = (y * self.w + x) * 2;
        i16::from_le_bytes([self.elev[i], self.elev[i + 1]]) as f32
    }

    /// (balandlik metrda — ikki chiziqli interpolyatsiya, tur — eng yaqin katak).
    pub fn sample(&self, d: D3) -> (f32, u8) {
        let (lat, lon) = lat_lon(d);
        let fx = lon / 360.0 * self.w as f64 - 0.5;
        let fy = ((90.0 - lat) / 180.0 * self.h as f64 - 0.5).clamp(0.0, self.h as f64 - 1.0);
        let x0 = fx.floor();
        let (tx, ty) = ((fx - x0) as f32, (fy - fy.floor()) as f32);
        let xi = |x: f64| (x.rem_euclid(self.w as f64)) as usize;
        let (xa, xb) = (xi(x0), xi(x0 + 1.0));
        let (ya, yb) = (fy.floor() as usize, (fy.floor() as usize + 1).min(self.h - 1));
        let top = self.e(xa, ya) * (1.0 - tx) + self.e(xb, ya) * tx;
        let bot = self.e(xa, yb) * (1.0 - tx) + self.e(xb, yb) * tx;
        let el = top * (1.0 - ty) + bot * ty;
        let (nx, ny) = (xi(fx.round()), (fy.round() as usize).min(self.h - 1));
        (el, self.bio[ny * self.w + nx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(lat: f64, lon: f64) -> (f32, u8) {
        get().sample(latlon_dir(lat, lon))
    }

    #[test]
    fn tashkent_haqiqiy_joyda() {
        let (el, b) = at(41.3, 69.28);
        assert!(el > 350.0 && el < 900.0, "Toshkent balandligi {el} m");
        assert_eq!(b, SAVANNA);
    }

    #[test]
    fn mashhur_joylar() {
        assert_eq!(at(23.0, 10.0).1, DESERT, "Sahara");
        assert_eq!(at(-3.0, -60.0 + 360.0).1, FOREST, "Amazonka");
        assert_eq!(at(62.0, 100.0).1, FOREST, "Sibir tayga");
        assert_eq!(at(72.0, -40.0 + 360.0).1, ICE, "Grenlandiya");
        assert_eq!(at(0.0, 180.0).1, WATER, "Tinch okean");
        assert!(at(28.0, 87.0).0 > 3000.0, "Himolay");
        assert!(at(0.0, 180.0).0 < -3000.0, "okean tubi");
        assert_eq!(at(-85.0, 0.0).1, ICE, "Antarktida");
    }

    #[test]
    fn lat_lon_aylanadi() {
        for &(la, lo) in &[(41.3, 69.28), (-33.9, 151.2), (10.0, 350.0), (89.0, 12.0)] {
            let (a, b) = lat_lon(latlon_dir(la, lo));
            assert!((a - la).abs() < 1e-9 && (b - lo).abs() < 1e-9, "{la},{lo} -> {a},{b}");
        }
    }

    #[test]
    fn shar_yuzida_uzluksiz() {
        // 0 va 360 daraja uzunlik tutashuvida sakrash yo'q
        let (a, _) = at(10.0, 359.99);
        let (b, _) = at(10.0, 0.01);
        assert!((a - b).abs() < 60.0, "{a} {b}");
    }
}
