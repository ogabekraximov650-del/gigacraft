//! Nur otish (DDA): qaysi blokka qaralayotganini topadi.
use crate::blocks::solid;
use crate::math::V3;
use crate::world::World;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub pos: [i64; 3],
    /// Tegilgan yuzning tashqi normali (shu yerga yangi blok qo'yiladi).
    pub face: [i64; 3],
    pub dist: f32,
}

pub fn raycast(w: &World, o: [f64; 3], d: V3, max: f32) -> Option<Hit> {
    let dir = [d.x as f64, d.y as f64, d.z as f64];
    let mut cell = [o[0].floor() as i64, o[1].floor() as i64, o[2].floor() as i64];
    if solid(w.block(cell[0], cell[1], cell[2])) {
        return None;
    }
    let mut step = [0i64; 3];
    let mut tmax = [f64::INFINITY; 3];
    let mut tdelta = [f64::INFINITY; 3];
    for a in 0..3 {
        if dir[a] > 0.0 {
            step[a] = 1;
            tdelta[a] = 1.0 / dir[a];
            tmax[a] = ((cell[a] + 1) as f64 - o[a]) / dir[a];
        } else if dir[a] < 0.0 {
            step[a] = -1;
            tdelta[a] = -1.0 / dir[a];
            tmax[a] = (o[a] - cell[a] as f64) / -dir[a];
        }
    }
    let max = max as f64;
    loop {
        let a = if tmax[0] < tmax[1] && tmax[0] < tmax[2] {
            0
        } else if tmax[1] < tmax[2] {
            1
        } else {
            2
        };
        let t = tmax[a];
        if t > max || !t.is_finite() {
            return None;
        }
        cell[a] += step[a];
        tmax[a] += tdelta[a];
        if solid(w.block(cell[0], cell[1], cell[2])) {
            let mut face = [0i64; 3];
            face[a] = -step[a];
            return Some(Hit { pos: cell, face, dist: t as f32 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::*;
    use crate::math::v3;

    #[test]
    fn pastga_nur_polga_uradi() {
        let w = World::new(1);
        w.set_block(3, 9000, 3, STONE);
        let h = raycast(&w, [3.5, 9005.5, 3.5], v3(0.0, -1.0, 0.0), 20.0).unwrap();
        assert_eq!(h.pos, [3, 9000, 3]);
        assert_eq!(h.face, [0, 1, 0]);
        assert!((h.dist - 4.5).abs() < 1e-4, "{}", h.dist);
    }

    #[test]
    fn havoda_hech_narsa_yoq() {
        let w = World::new(1);
        assert!(raycast(&w, [0.5, 9500.5, 0.5], v3(1.0, 0.0, 0.0).norm(), 50.0).is_none());
    }

    #[test]
    fn yon_tomonlama_va_manfiy() {
        let w = World::new(1);
        w.set_block(-5, 9000, 0, STONE);
        let h = raycast(&w, [0.5, 9000.5, 0.5], v3(-1.0, 0.0, 0.0), 20.0).unwrap();
        assert_eq!(h.pos, [-5, 9000, 0]);
        assert_eq!(h.face, [1, 0, 0]);
        // masofa cheklovi
        assert!(raycast(&w, [0.5, 9000.5, 0.5], v3(-1.0, 0.0, 0.0), 3.0).is_none());
    }

    #[test]
    fn qiya_nur() {
        let w = World::new(1);
        w.set_block(10, 9000, 10, STONE);
        let d = v3(10.0, -3.0, 10.0).norm();
        let h = raycast(&w, [0.5, 9003.5, 0.5], d, 40.0);
        assert!(h.is_some());
        assert_eq!(h.unwrap().pos[0], 10);
    }

    #[test]
    fn ichkarida_none() {
        let w = World::new(1);
        w.set_block(0, 9000, 0, STONE);
        assert!(raycast(&w, [0.5, 9000.5, 0.5], v3(1.0, 0.0, 0.0), 10.0).is_none());
    }
}
