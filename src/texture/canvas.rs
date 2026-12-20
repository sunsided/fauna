//! A picture while it is painted.

use glam::Vec3;

use crate::math::{self, count, float, index};
use crate::species::Rgb;
use crate::texture::Photo;

/// The alpha at which the shaders cut.
const CUT: f32 = 0.5;
/// How much of the height of a photo laid over a picture shows; the rest is the painted height.
pub(super) const PHOTO_HEIGHT: f32 = 0.5;

/// A point of a picture.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Texel {
    /// sRGB colour.
    pub color: Vec3,
    /// Coverage from 0 to 1.
    pub alpha: f32,
    /// Height of the surface.
    pub height: f32,
    /// How much light shines through, from 0 to 1.
    pub glow: f32,
}

/// A square picture.
#[derive(Clone, Debug)]
pub(super) struct Canvas {
    /// Width and height.
    pub size: u32,
    /// The rows, from the base of a leaf to its tip.
    pub texels: Vec<Texel>,
    /// Whether the picture repeats, so that its edges meet.
    pub tiles: bool,
    /// How strongly heights show, as texels per unit of height.
    pub relief: f32,
    /// The colours for [`Self::pixelate`].
    pub palette: Vec<Vec3>,
}

impl Canvas {
    /// An empty picture with transparent texels in `color`, so that edges have no dark seam.
    pub fn new(size: u32, color: Rgb, palette: &[Rgb]) -> Self {
        let texel = Texel {
            color: Vec3::from(color),
            ..Texel::default()
        };

        Self {
            size,
            texels: vec![texel; index(size * size)],
            tiles: false,
            relief: 0.012,
            palette: palette.iter().copied().map(Vec3::from).collect(),
        }
    }

    /// Paint every texel of a repeating, opaque picture from its place, both from 0 to 1.
    pub fn tile(
        size: u32,
        relief: f32,
        palette: &[Rgb],
        paint: impl Fn(f32, f32) -> Texel,
    ) -> Self {
        let mut canvas = Self::new(size, [0.0; 3], palette);
        canvas.tiles = true;
        canvas.relief = relief;
        for (i, texel) in (0..).zip(&mut canvas.texels) {
            *texel = paint(super::middle(i % size, size), super::middle(i / size, size));
        }

        canvas
    }

    /// Lay `photo` over the picture with [`Detail::lay`], `hue` of its colour showing,
    /// stretched to cover it once. Each texel takes the average of the texels of `photo` under
    /// it, or where the photo is smaller, the photo between its texels.
    pub fn overlay(mut self, photo: &Photo, hue: f32) -> Self {
        let detail = Detail::new(photo, hue, 1.0);
        let scale = (photo.size / self.size).max(1);
        let size = self.size;
        for (i, texel) in (0..).zip(&mut self.texels) {
            if photo.size < size {
                let seen = photo.between(
                    super::middle(i % size, size),
                    super::middle(i / size, size),
                );
                *texel = detail.lay(*texel, seen);
                continue;
            }
            let first = |t: u32| t * photo.size / size;
            let (column, row) = (first(i % size), first(i / size));
            let mut sum = [0.0; 4];
            for j in 0..scale * scale {
                let seen = photo.texel(column + j % scale, row + j / scale);
                for (sum, channel) in sum.iter_mut().zip(seen) {
                    *sum += channel;
                }
            }
            *texel = detail.lay(*texel, sum.map(|c| c / float(scale * scale)));
        }

        self
    }

    /// Put `texel` over the one at column `x` and row `y`. The outermost texels stay empty, so
    /// that nothing shows at the opposite edge.
    pub fn blend(&mut self, x: u32, y: u32, texel: Texel) {
        let inner = 1..self.size - 1;
        if !inner.contains(&x) || !inner.contains(&y) || texel.alpha <= 0.0 {
            return;
        }

        let below = &mut self.texels[index(y * self.size + x)];
        let share = texel.alpha;
        below.color = below.color.lerp(texel.color, share);
        below.height = math::lerp(below.height, texel.height, share);
        below.glow = math::lerp(below.glow, texel.glow, share);
        below.alpha += (1.0 - below.alpha) * share;
    }

    /// The picture at half the size.
    fn half(&self) -> Self {
        self.shrink(2)
    }

    /// The picture `n` times smaller, with averaged texels.
    fn shrink(&self, n: u32) -> Self {
        let size = (self.size / n).max(1);
        let texels = (0..size * size)
            .map(|i| self.average(i % size * n, i / size * n, n))
            .collect();

        Self {
            size,
            texels,
            palette: self.palette.clone(),
            relief: self.relief,
            ..*self
        }
    }

    /// The average of `n` by `n` texels from column `x` and row `y` on.
    fn average(&self, x: u32, y: u32, n: u32) -> Texel {
        let mut sum = Texel::default();
        let mut weight = 0.0;
        for i in 0..n * n {
            let texel = self.texels[index((y + i / n) * self.size + x + i % n)];
            // Transparent texels hardly count for the colour.
            let share = texel.alpha + 1e-3;
            weight += share;
            // Squares are close enough to linear light.
            sum.color += texel.color * texel.color * share;
            sum.height += texel.height * share;
            sum.glow += texel.glow * share;
            sum.alpha += texel.alpha;
        }

        let root = |c: f32| (c / weight).sqrt();

        Texel {
            color: Vec3::new(root(sum.color.x), root(sum.color.y), root(sum.color.z)),
            alpha: sum.alpha / float(n * n),
            height: sum.height / weight,
            glow: sum.glow / weight,
        }
    }

    /// The share of texels that the shaders draw if alpha is multiplied by `scale`.
    fn coverage(&self, scale: f32) -> f32 {
        let solid = self
            .texels
            .iter()
            .filter(|t| t.alpha * scale >= CUT)
            .count();

        float(count(solid)) / float(count(self.texels.len()))
    }

    /// Scale alpha so that the share `target` of the texels is drawn (Castaño, "Computing Alpha
    /// Mipmaps", 2010). Otherwise leaves would vanish in the distance.
    fn keep_coverage(&mut self, target: f32) {
        let (mut low, mut high) = (0.0, 8.0);
        for _ in 0..12 {
            let scale = f32::midpoint(low, high);
            if self.coverage(scale) < target {
                low = scale;
            } else {
                high = scale;
            }
        }

        for texel in &mut self.texels {
            texel.alpha = (texel.alpha * high).min(1.0);
        }
    }

    /// The picture and its smaller versions, down to one texel.
    pub fn mip_chain(&self) -> Vec<Self> {
        let target = self.coverage(1.0);
        let mut chain = vec![self.clone()];
        while let Some(last) = chain.last().filter(|c| c.size > 1) {
            let mut next = last.half();
            if target > 0.0 && target < 1.0 {
                next.keep_coverage(target);
            }
            chain.push(next);
        }

        chain
    }

    /// The picture as pixel art: `n` times smaller, with hard edges, in the colours of the palette.
    pub fn pixelate(&self, n: u32) -> Self {
        let target = self.coverage(1.0);
        let mut small = self.shrink(n);
        if target > 0.0 && target < 1.0 {
            small.keep_coverage(target);
        }

        for texel in &mut small.texels {
            texel.alpha = f32::from(texel.alpha >= CUT);
            let distance = |c: &Vec3| c.distance_squared(texel.color);
            let nearest = self
                .palette
                .iter()
                .min_by(|a, b| distance(a).total_cmp(&distance(b)));
            texel.color = nearest.copied().unwrap_or(texel.color);
        }

        small
    }

    /// The height at a texel next to column `x` and row `y`.
    fn height(&self, x: u32, y: u32, dx: i32, dy: i32) -> f32 {
        let step = |at: u32, d: i32| {
            let next = at.saturating_add_signed(d);
            match (self.tiles, d < 0 && at == 0) {
                (true, true) => self.size - 1,
                (true, false) => next % self.size,
                (false, _) => next.min(self.size - 1),
            }
        };

        self.texels[index(step(y, dy) * self.size + step(x, dx))].height
    }

    /// Colour and alpha as bytes.
    pub fn color_bytes(&self) -> Vec<u8> {
        let bytes = |t: &Texel| [t.color.x, t.color.y, t.color.z, t.alpha].map(math::unorm8);

        self.texels.iter().flat_map(bytes).collect()
    }

    /// Normal, height and glow as bytes.
    pub fn normal_bytes(&self) -> Vec<u8> {
        let strength = self.relief * float(self.size);

        (0..)
            .zip(&self.texels)
            .flat_map(|(i, texel)| {
                let (x, y) = (i % self.size, i / self.size);
                let dx = self.height(x, y, -1, 0) - self.height(x, y, 1, 0);
                let dy = self.height(x, y, 0, -1) - self.height(x, y, 0, 1);
                let normal = Vec3::new(dx * strength * 0.5, dy * strength * 0.5, 1.0).normalize();
                [
                    normal.x * 0.5 + 0.5,
                    normal.y * 0.5 + 0.5,
                    texel.height,
                    texel.glow,
                ]
                .map(math::unorm8)
            })
            .collect()
    }
}

/// `a` with a share of `t` of `b`.
pub(super) fn mix(a: Rgb, b: Rgb, t: f32) -> Vec3 {
    Vec3::from(a).lerp(Vec3::from(b), t.clamp(0.0, 1.0))
}

/// A few shades from `dark` to `light` and a little beyond.
pub(super) fn ramp(dark: Rgb, light: Rgb) -> [Rgb; 5] {
    [-0.35, 0.05, 0.42, 0.78, 1.12].map(|t| {
        let color = Vec3::from(dark) + (Vec3::from(light) - Vec3::from(dark)) * t;
        color.clamp(Vec3::ZERO, Vec3::ONE).to_array()
    })
}

/// A photo laid over painted texels: the painted colours and shapes stay, and the photo gives its
/// fine light and dark, some of its colour and [`PHOTO_HEIGHT`] of the height.
pub(super) struct Detail<'a> {
    /// The photo.
    pub photo: &'a Photo,
    /// Its mean lightness, from 0 to 1.
    mean: f32,
    /// How much of its colour shows.
    hue: f32,
    /// How much of its light and dark shows.
    contrast: f32,
}

impl<'a> Detail<'a> {
    /// `photo`, `hue` of whose colour and `contrast` of whose light and dark show.
    pub fn new(photo: &'a Photo, hue: f32, contrast: f32) -> Self {
        let lightness = |c: &[u8; 4]| (f32::from(c[0]) + f32::from(c[1]) + f32::from(c[2])) / 765.0;
        let mean =
            photo.texels.iter().map(lightness).sum::<f32>() / float(count(photo.texels.len()));

        Self {
            photo,
            mean,
            hue,
            contrast,
        }
    }

    /// `texel` with `seen`, a texel of the photo from 0 to 1, laid over it.
    pub fn lay(&self, mut texel: Texel, seen: [f32; 4]) -> Texel {
        let [red, green, blue, height] = seen;
        let seen = Vec3::new(red, green, blue);
        let detail = math::lerp(
            1.0,
            (seen.element_sum() / 3.0) / self.mean.max(1e-3),
            self.contrast,
        );
        texel.color = (texel.color * detail)
            .lerp(seen, self.hue)
            .clamp(Vec3::ZERO, Vec3::ONE);
        texel.height = math::lerp(texel.height, height, PHOTO_HEIGHT);

        texel
    }
}
