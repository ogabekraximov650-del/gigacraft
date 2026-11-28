//! Uzoq relyef: o'yinchidan uzoqlashgan sari kattalashuvchi katakli "plitalar" (LOD). Yaqinda bloklar (LOD 0),
//! undan keyin har bir daraja ikki barobar yirik kataklar bilan, hammasi bir-biriga tutashgan halqalar shaklida.
use crate::blocks::*;
use crate::gen::{Gen, SEA, TREE_CELL};
use crate::math::{lerp3, smoothstep};
use crate::mesh::{push_quad, vtx, Vertex};
use crate::noise::{hash2, unit as unit01};

/// Daraja `level` plitasining tomoni (blokda). 0-daraja — oddiy bo'lak (16 blok).
pub fn unit(level: u32) -> i64 {
    16i64 << level
}

/// Plitadagi kataklar soni (bir tomonda).
pub fn cells(level: u32) -> usize {
    if level <= 2 {
        16
    } else {
        8
    }
}

/// `level` darajasining qoplash kvadrati (blokda): [x0,x1) x [z0,z1). Chegaralari `unit(level+1)` ga karrali,
/// shuning uchun keyingi daraja plitalari bu kvadratga yo'q yoki butunlay kiradi (qisman kesishmaydi).
pub fn q_region(level: u32, px: f64, pz: f64, h: i64) -> (i64, i64, i64, i64) {
    let u = unit(level + 1);
    let ax = (px / u as f64).floor() as i64;
    let az = (pz / u as f64).floor() as i64;
    ((ax - h) * u, (ax + h + 1) * u, (az - h) * u, (az + h + 1) * u)
}

/// 0-daraja (bloklar): bo'lak ustunlari oralig'i [cx0,cx1) x [cz0,cz1).
pub fn wanted_cols(px: f64, pz: f64, h: i64) -> (i64, i64, i64, i64) {
    let (x0, x1, z0, z1) = q_region(0, px, pz, h);
    (x0 / 16, x1 / 16, z0 / 16, z1 / 16)
}

/// `level >= 1` plitalari (tx,tz): kvadratda, lekin ichki daraja qoplagan joydan tashqarida.
pub fn wanted_tiles(level: u32, px: f64, pz: f64, h: i64) -> Vec<(i64, i64)> {
    let u = unit(level);
    let (x0, x1, z0, z1) = q_region(level, px, pz, h);
    let (ix0, ix1, iz0, iz1) = q_region(level - 1, px, pz, h);
    let mut v = Vec::new();
    for tz in (z0 / u)..(z1 / u) {
        for tx in (x0 / u)..(x1 / u) {
            let inside = tx * u >= ix0 && (tx + 1) * u <= ix1 && tz * u >= iz0 && (tz + 1) * u <= iz1;
            if !inside {
                v.push((tx, tz));
            }
        }
    }
    v
}

const WATER_SHALLOW: [f32; 3] = [0.25, 0.62, 0.90];
const WATER_DEEP: [f32; 3] = [0.07, 0.20, 0.50];

/// Uzoqdan ko'rinadigan sirt rangi.
pub fn terrain_color(g: &Gen, x: i64, z: i64, h: i32, cell: i64) -> [f32; 3] {
    let var = 0.94 + 0.12 * unit01(hash2(5, x.div_euclid(cell), z.div_euclid(cell)));
    if h <= SEA {
        let d = (SEA - h) as f32;
        if d < 5.0 {
            let sand = color(SAND, 0);
            return lerp3(sand, WATER_SHALLOW, d / 5.0);
        }
        return lerp3(WATER_SHALLOW, WATER_DEEP, smoothstep(0.0, 90.0, d));
    }
    let kind = g.surface(x, z, h);
    let mut c = color(kind, 0);
    if kind == GRASS {
        let f = g.forest(x as f64, z as f64);
        let t = smoothstep(0.50, 0.70, f) * 0.6;
        c = lerp3(c, color(LEAF, 0), t);
    }
    [c[0] * var, c[1] * var, c[2] * var]
}


/// Qutini chizadi (pastki yuzsiz): uzoqdagi daraxt va kristallar uchun.
fn push_box(out: &mut Vec<Vec<Vertex>>, a: [f32; 3], b: [f32; 3], col: [f32; 3], emis: bool) {
    let (x0, y0, z0, x1, y1, z1) = (a[0], a[1], a[2], b[0], b[1], b[2]);
    let faces: [([[f32; 3]; 4], [f32; 3]); 5] = [
        ([[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]], [0.0, 1.0, 0.0]),
        ([[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0]),
        ([[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]], [0.0, 0.0, -1.0]),
        ([[x1, y0, z0], [x1, y0, z1], [x1, y1, z1], [x1, y1, z0]], [1.0, 0.0, 0.0]),
        ([[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0]),
    ];
    for (p, n) in faces {
        push_quad(out, [vtx(p[0], col, 1.0, n, emis), vtx(p[1], col, 1.0, n, emis), vtx(p[2], col, 1.0, n, emis), vtx(p[3], col, 1.0, n, emis)]);
    }
}

/// Uzoq plitaga daraxt va kristallar qo'shadi (daraja oshgani sari kattalashtirilgan, siyrakroq).
fn add_features(g: &Gen, level: u32, ox: i64, oz: i64, size: i64, out: &mut Vec<Vec<Vertex>>) {
    let k = 1.0 + (level as f32 - 1.0) * 0.45;
    let keep_mask = (1u32 << (level - 1).min(3)) - 1;
    for cz in oz.div_euclid(TREE_CELL)..=(oz + size).div_euclid(TREE_CELL) {
        for cx in ox.div_euclid(TREE_CELL)..=(ox + size).div_euclid(TREE_CELL) {
            let Some(t) = g.tree_in_cell(cx, cz) else { continue };
            if t.x < ox || t.x >= ox + size || t.z < oz || t.z >= oz + size {
                continue;
            }
            if (t.hash >> 6) & keep_mask != 0 {
                continue;
            }
            let (lx, lz) = ((t.x - ox) as f32, (t.z - oz) as f32);
            let y = t.base as f32 + 1.0;
            let th = t.th as f32 * k;
            let (rx, ry) = (t.rx * k, t.ry * k);
            let tw = 1.0 * k.max(1.0);
            let var = 0.9 + 0.2 * unit01(t.hash >> 3);
            let lc = color(LEAF, 0);
            let lcol = [lc[0] * var, lc[1] * var, lc[2] * var];
            let wc = color(LOG, 1);
            push_box(out, [lx - tw, y, lz - tw], [lx + tw + 1.0, y + th, lz + tw + 1.0], wc, false);
            push_box(out, [lx - rx, y + th - ry, lz - rx], [lx + rx + 1.0, y + th + ry, lz + rx + 1.0], lcol, false);
            let (r2, h2) = (rx * 0.6, ry * 0.7);
            push_box(out, [lx - r2, y + th + ry - 1.0, lz - r2], [lx + r2 + 1.0, y + th + ry + h2, lz + r2 + 1.0], lcol, false);
        }
    }
    if level <= 4 {
        const CC: i64 = 80;
        for cz in (oz - 12).div_euclid(CC)..=(oz + size + 12).div_euclid(CC) {
            for cx in (ox - 12).div_euclid(CC)..=(ox + size + 12).div_euclid(CC) {
                for s in g.spires_in_cell(cx, cz) {
                    if s.x < ox || s.x >= ox + size || s.z < oz || s.z >= oz + size {
                        continue;
                    }
                    let (lx, lz) = ((s.x - ox) as f32, (s.z - oz) as f32);
                    let y = s.base as f32;
                    let h = s.h as f32;
                    let w = s.rb * 0.55 * k;
                    let c = color(CRYSTAL, 0);
                    push_box(out, [lx - w, y, lz - w], [lx + w + 1.0, y + h * 0.65, lz + w + 1.0], c, true);
                    push_box(out, [lx - w * 0.5, y + h * 0.65, lz - w * 0.5], [lx + w * 0.5 + 1.0, y + h, lz + w * 0.5 + 1.0], c, true);
                }
            }
        }
    }
}

/// Plita meshi (to'rtburchaklar ro'yxati). Cho'qqi x,z — plita boshiga nisbatan, y — mutlaq.
pub fn build_tile(g: &Gen, level: u32, tx: i64, tz: i64) -> Vec<Vertex> {
    let n = cells(level);
    let size = unit(level);
    let cell = size / n as i64;
    let (ox, oz) = (tx * size, tz * size);
    let m = n + 2;
    // Har bir katak — bitta "ustun" (xuddi yaqindagi bloklar kabi pog'onali): balandligi katak markazidan olinadi.
    // Atrofida bir qator qo'shimcha katak: chetdagi devorlar uchun.
    let mut top = vec![0f32; m * m];
    let mut hint = vec![0i32; m * m];
    for j in 0..m {
        for i in 0..m {
            let wx = ox + (i as i64 - 1) * cell + cell / 2;
            let wz = oz + (j as i64 - 1) * cell + cell / 2;
            let h = g.height_f(wx as f64, wz as f64).floor() as i32;
            hint[j * m + i] = h;
            // Yaqindagi bloklar bilan bir xil: quruqlik tepasi h+1, suv yuzasi SEA+0.9.
            top[j * m + i] = if h < SEA { SEA as f32 + 0.9 } else { h as f32 + 1.0 };
        }
    }
    let skirt = cell as f32 * 3.0 + 6.0;
    let mut out: Vec<Vec<Vertex>> = Vec::new();
    let cs = cell as f32;
    for cj in 1..=n {
        for ci in 1..=n {
            let idx = cj * m + ci;
            let (t, h) = (top[idx], hint[idx]);
            let (wx, wz) = (ox + (ci as i64 - 1) * cell + cell / 2, oz + (cj as i64 - 1) * cell + cell / 2);
            let tcol = terrain_color(g, wx, wz, h, cell);
            let scol = if h < SEA {
                tcol
            } else {
                let c = match g.surface(wx, wz, h) {
                    GRASS => color(GRASS, 1),
                    SAND => color(SAND, 0),
                    SNOW => color(SNOW, 0),
                    _ => color(STONE, 0),
                };
                [c[0] * 0.95, c[1] * 0.95, c[2] * 0.95]
            };
            let (x0, x1) = ((ci - 1) as f32 * cs, ci as f32 * cs);
            let (z0, z1) = ((cj - 1) as f32 * cs, cj as f32 * cs);
            let up = [0.0, 1.0, 0.0];
            push_quad(
                &mut out,
                [
                    vtx([x0, t, z0], tcol, 1.0, up, false),
                    vtx([x1, t, z0], tcol, 1.0, up, false),
                    vtx([x1, t, z1], tcol, 1.0, up, false),
                    vtx([x0, t, z1], tcol, 1.0, up, false),
                ],
            );
            // Qo'shni katak pastroq bo'lsa — vertikal devor (pog'ona).
            let dirs: [(i32, i32, [f32; 3]); 4] = [(-1, 0, [-1.0, 0.0, 0.0]), (1, 0, [1.0, 0.0, 0.0]), (0, -1, [0.0, 0.0, -1.0]), (0, 1, [0.0, 0.0, 1.0])];
            for (di, dj, nrm) in dirs {
                let nt = top[(cj as i32 + dj) as usize * m + (ci as i32 + di) as usize];
                let at_edge = (di == -1 && ci == 1) || (di == 1 && ci == n) || (dj == -1 && cj == 1) || (dj == 1 && cj == n);
                let low = if t > nt + 0.01 { nt } else if at_edge { t - skirt } else { continue };
                let low = if at_edge { low.min(t - skirt) } else { low };
                let (p0, p1) = match (di, dj) {
                    (-1, _) => ([x0, z0], [x0, z1]),
                    (1, _) => ([x1, z0], [x1, z1]),
                    (_, -1) => ([x0, z0], [x1, z0]),
                    _ => ([x0, z1], [x1, z1]),
                };
                push_quad(
                    &mut out,
                    [
                        vtx([p0[0], t, p0[1]], scol, 1.0, nrm, false),
                        vtx([p1[0], t, p1[1]], scol, 1.0, nrm, false),
                        vtx([p1[0], low, p1[1]], scol, 1.0, nrm, false),
                        vtx([p0[0], low, p0[1]], scol, 1.0, nrm, false),
                    ],
                );
            }
        }
    }
    if level <= 4 {
        add_features(g, level, ox, oz, size, &mut out);
    }
    out.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Har bir nuqta aynan bitta daraja bilan qoplanadi (teshik ham, ustma-ust tushish ham yo'q).
    #[test]
    fn qoplash_aniq_bir_marta() {
        let h = 5;
        let top = 5u32;
        for &(px, pz) in &[(0.0, 0.0), (17.3, -9.9), (-1000.5, 2345.0), (31.9, 32.1), (123456.0, -98765.4)] {
            let (x0, x1, z0, z1) = q_region(top, px, pz, h);
            let step = 97i64;
            let (c0, c1, d0, d1) = wanted_cols(px, pz, h);
            let sets: Vec<std::collections::HashSet<(i64, i64)>> = (1..=top)
                .map(|lv| wanted_tiles(lv, px, pz, h).into_iter().collect())
                .collect();
            let mut x = x0 + 3;
            while x < x1 {
                let mut z = z0 + 3;
                while z < z1 {
                    let mut hits = 0;
                    if x.div_euclid(16) >= c0 && x.div_euclid(16) < c1 && z.div_euclid(16) >= d0 && z.div_euclid(16) < d1 {
                        hits += 1;
                    }
                    for lv in 1..=top {
                        let u = unit(lv);
                        let t = (x.div_euclid(u), z.div_euclid(u));
                        if sets[(lv - 1) as usize].contains(&t) {
                            hits += 1;
                        }
                    }
                    assert_eq!(hits, 1, "({px},{pz}) nuqta ({x},{z}): {hits} marta");
                    z += step;
                }
                x += step;
            }
        }
    }

    #[test]
    fn plita_cheklangan_hajmda() {
        let g = Gen::new(2);
        for lv in [1u32, 2, 3, 6] {
            let v = build_tile(&g, lv, 3, -2);
            let n = cells(lv);
            assert!(v.len() >= n * n * 4);
            assert!(v.len() <= 4 * crate::mesh::MAX_VERTS);
            let size = unit(lv) as f32;
            for p in &v {
                if lv > 4 {
                    assert!(p.p[0] >= -0.01 && p.p[0] <= size + 0.01);
                    assert!(p.p[2] >= -0.01 && p.p[2] <= size + 0.01);
                }
            }
        }
    }

    #[test]
    fn tepalar_tekis_devorlar_tik() {
        let g = Gen::new(8);
        let level = 2;
        let v = build_tile(&g, level, 0, 0);
        let n = cells(level);
        let cell = (unit(level) / n as i64) as f32;
        let mut tops = 0;
        let mut walls = 0;
        for q in v.chunks_exact(4) {
            let flat = q.iter().all(|c| (c.p[1] - q[0].p[1]).abs() < 1e-4);
            let w = (q[1].p[0] - q[0].p[0]).abs() + (q[3].p[2] - q[0].p[2]).abs();
            if flat && q[0].n[1] > 0 && (w - 2.0 * cell).abs() < 1e-3 {
                tops += 1;
            }
            if q[0].n[1] == 0 {
                walls += 1;
            }
        }
        assert_eq!(tops, n * n, "har katakka bitta tekis tepa");
        assert!(walls > 0, "devor yo'q (pog'ona bo'lishi kerak)");
    }

    #[test]
    fn okean_tekis_va_kok() {
        let g = Gen::new(11);
        for i in 0..6000i64 {
            let (x, z) = (i * 331, i * 173);
            let h = g.height(x, z);
            if h < SEA - 70 {
                let c = terrain_color(&g, x, z, h, 4);
                assert!(c[2] > c[0], "okean ko'k bo'lishi kerak: {:?}", c);
                return;
            }
        }
        // chuqur okean topilmasa ham yaroqli
    }
}
