//! Simple things made of triangles.

use fauna::Seed;
use fauna::math::{TAU, count, float, sin_cos};
use fauna::seed::{Key, Purpose};
use game_toolkit::prelude::MeshVertex;
use glam::Vec3;

/// Something to look at and to grow on.
#[derive(Default)]
pub struct Prop {
    /// The corners of the triangles.
    pub vertices: Vec<MeshVertex>,
    /// Three for each triangle.
    pub indices: Vec<u32>,
}

/// The colour `base`, brighter or darker by a share.
fn shade(base: [f32; 3], by: f32) -> [f32; 4] {
    let [r, g, b] = base.map(|c| (c * (1.0 + by)).clamp(0.0, 1.0));

    [r, g, b, 1.0]
}

impl Prop {
    /// Add a flat piece with the given corners, counter-clockwise.
    fn quad(&mut self, corners: [Vec3; 4], color: [f32; 4]) {
        let first = count(self.vertices.len());
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize_or(Vec3::Y);
        for corner in corners {
            let vertex = MeshVertex::new(corner.to_array(), normal.to_array()).with_color(color);
            self.vertices.push(vertex);
        }
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }

    /// Add a box from `low` to `high`.
    fn cuboid(&mut self, low: Vec3, high: Vec3, color: [f32; 4]) {
        for axis in 0..3 {
            let [across, up] = [(axis + 1) % 3, (axis + 2) % 3];
            for is_far in [false, true] {
                let corner = |du: bool, dv: bool| {
                    let mut p = low;
                    p[axis] = if is_far { high[axis] } else { low[axis] };
                    p[across] = if du { high[across] } else { low[across] };
                    p[up] = if dv { high[up] } else { low[up] };
                    p
                };
                let [a, b, c, d] = [
                    corner(false, false),
                    corner(true, false),
                    corner(true, true),
                    corner(false, true),
                ];
                self.quad(if is_far { [a, b, c, d] } else { [a, d, c, b] }, color);
            }
        }
    }

    /// Add a grid of `rows` by `columns` quads that wraps around, with smooth normals, through
    /// the points that `at` gives for a row and a column.
    fn revolve(&mut self, rows: u32, columns: u32, color: [f32; 3], at: impl Fn(u32, u32) -> Vec3) {
        let first = count(self.vertices.len());
        for row in 0..=rows {
            for column in 0..columns {
                let around =
                    at(row, (column + 1) % columns) - at(row, (column + columns - 1) % columns);
                let along = at((row + 1).min(rows), column) - at(row.saturating_sub(1), column);
                let normal = along.cross(around).normalize_or(Vec3::Y);
                let spot = Key::new(Seed(3))
                    .child(row * columns + column)
                    .signed(Purpose::Tint);
                let vertex = MeshVertex::new(at(row, column).to_array(), normal.to_array());
                self.vertices
                    .push(vertex.with_color(shade(color, spot * 0.10)));
            }
        }

        for row in 0..rows {
            for column in 0..columns {
                let next = (column + 1) % columns;
                let [a, b] = [row * columns, (row + 1) * columns].map(|r| first + r);
                self.indices.extend([
                    a + column,
                    b + column,
                    b + next,
                    a + column,
                    b + next,
                    a + next,
                ]);
            }
        }
    }
}

/// A large round piece of ground that gets lighter outwards.
pub fn ground() -> Prop {
    let mut prop = Prop::default();
    let radius = |row: u32| {
        if row == 0 {
            0.0
        } else {
            0.35 * 1.45_f32.powi(row.cast_signed())
        }
    };
    prop.revolve(19, 64, [0.33, 0.32, 0.22], |row, column| {
        let (s, c) = sin_cos(float(column) / 64.0 * TAU);
        Vec3::new(s * radius(row), 0.0, c * radius(row))
    });
    for vertex in &mut prop.vertices {
        vertex.normal = [0.0, 1.0, 0.0];
        vertex.color = [0.33, 0.32, 0.22, 1.0];
    }

    prop
}

/// An old stone wall, 5 m wide and 2.8 m high. Its front is at `z = 0.15`.
pub fn wall() -> Prop {
    /// Number of rows of stones.
    const ROWS: u32 = 11;
    let mut prop = Prop::default();
    let key = Key::new(Seed(11));
    let height = 2.8 / float(ROWS);
    for row in 0..ROWS {
        let low = float(row) * height;
        let mut x = -2.5;
        let mut i = 0;
        while x < 2.5 {
            let stone = key.child(row * 100 + i);
            let mut end = x + 0.32 + 0.30 * stone.unit(Purpose::Length);
            if end > 2.2 {
                end = 2.5;
            }
            let out = 0.15 + 0.012 * stone.signed(Purpose::Radius);
            let tone = [0.52, 0.48, 0.42];
            let gap = 0.006;
            prop.cuboid(
                Vec3::new(x + gap, low + gap, -out),
                Vec3::new(end - gap, low + height - gap, out),
                shade(tone, stone.signed(Purpose::Tint) * 0.16),
            );
            x = end;
            i += 1;
        }
    }
    prop.cuboid(
        Vec3::new(-2.49, 0.0, -0.13),
        Vec3::new(2.49, 2.79, 0.13),
        shade([0.30, 0.28, 0.25], 0.0),
    );

    prop
}

/// A round stone, about 1.2 m wide.
pub fn boulder() -> Prop {
    let mut prop = Prop::default();
    let bumps: Vec<_> = (0..14)
        .map(|i| {
            let key = Key::new(Seed(5)).child(i);
            let dir = Vec3::new(
                key.signed(Purpose::BendX),
                key.signed(Purpose::Angle),
                key.signed(Purpose::BendZ),
            );
            (dir.normalize_or(Vec3::X), key.signed(Purpose::Length))
        })
        .collect();
    prop.revolve(40, 64, [0.46, 0.45, 0.42], |row, column| {
        let (s, c) = sin_cos(float(column) / 64.0 * TAU);
        let (around, up) = sin_cos(float(row) / 40.0 * TAU * 0.5);
        let dir = Vec3::new(s * around, up, c * around);
        let bump: f32 = bumps
            .iter()
            .map(|(b, h)| h * (dir.dot(*b).max(0.0)).powi(6))
            .sum();
        dir * Vec3::new(0.72, 0.52, 0.62) * (1.0 + 0.16 * bump) + Vec3::Y * 0.22
    });

    prop
}

/// A pole wrapped in coir, as gardeners give it to climbing house plants.
pub fn pole() -> Prop {
    let mut prop = Prop::default();
    let rows = 120;
    prop.revolve(rows, 28, [0.36, 0.25, 0.15], |row, column| {
        let turn = float(column) / 28.0;
        let (s, c) = sin_cos(turn * TAU);
        let (_, wave) = sin_cos((float(row) / 4.0 + turn) * TAU);
        // The first row closes the top.
        let radius = if row > 0 { 0.065 + 0.004 * wave } else { 0.0 };
        Vec3::new(
            s * radius,
            2.0 - float(row.max(1) - 1) / float(rows - 1) * 2.0,
            c * radius,
        )
    });
    prop
}

/// Two posts with a beam across, 2.5 m high.
pub fn pergola() -> Prop {
    let mut prop = Prop::default();
    let wood = shade([0.36, 0.27, 0.19], 0.0);
    for x in [-1.1, 1.1] {
        prop.cuboid(
            Vec3::new(x - 0.07, 0.0, -0.07),
            Vec3::new(x + 0.07, 2.4, 0.07),
            wood,
        );
    }
    prop.cuboid(
        Vec3::new(-1.6, 2.4, -0.08),
        Vec3::new(1.6, 2.55, 0.08),
        wood,
    );

    prop
}

/// A check that all triangles of a closed prop face outwards: their volume is positive.
#[cfg(test)]
fn volume(prop: &Prop) -> f32 {
    let at = |i: u32| Vec3::from(prop.vertices[fauna::math::index(i)].pos);
    let triangles = prop.indices.as_chunks::<3>().0.iter();

    triangles
        .map(|t| at(t[0]).dot(at(t[1]).cross(at(t[2]))) / 6.0)
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn props_face_outwards() {
        assert!(volume(&wall()) > 3.0);
        assert!(volume(&boulder()) > 0.5);
        let pole = volume(&pole());
        assert!(pole > 0.02, "{pole}");
    }
}
