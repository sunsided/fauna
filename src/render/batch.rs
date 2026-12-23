//! The plants that one view shows, ready to draw: the camera's, or that of a light.

use game_toolkit::prelude::wgpu;
use glam::Vec3;

use super::cull::{Blend, Shown, View};
use super::look::Looks;
use super::mesh::{GrowBuffer, Part};
use super::{Group, Instance, Settings, Stats};
use crate::horizon::Horizon;
use crate::mesh::LEVELS;

/// Instances of one mesh in the instance buffer.
struct Draw {
    /// The group in [`Plants::groups`](super::Plants).
    group: usize,
    /// The variant in the group.
    variant: usize,
    /// The level of detail.
    level: usize,
    /// The instances.
    instances: std::ops::Range<u32>,
    /// The squared distance from the camera to the nearest of them; 0 in a shadow map.
    near: f32,
}

/// What one view shows.
pub(super) struct Batch {
    /// Scratch: what is visible.
    shown: Shown,
    /// The draws.
    draws: Vec<Draw>,
    /// The instances of all draws.
    instances: GrowBuffer<Instance>,
    /// Whether it is for a shadow map, from above, the way [`Self::choose`] last chose.
    is_shadow: bool,
}

impl Batch {
    /// An empty batch.
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            shown: Shown::default(),
            draws: Vec::new(),
            instances: GrowBuffer::new(device, "fauna.instances"),
            is_shadow: false,
        }
    }

    /// Draw nothing.
    pub fn clear(&mut self) {
        self.draws.clear();
    }

    /// Choose from `groups` what `view` shows and the horizon does not hide, and send it to the GPU.
    pub fn choose(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        groups: &[Group],
        (view, horizon): (&View, Option<&Horizon>),
        settings: &Settings,
        blend: Blend,
    ) -> Stats {
        self.is_shadow = blend == Blend::Shadow;
        let mut stats = Stats::default();
        self.shown.clear();
        self.draws.clear();
        for (number, group) in groups.iter().enumerate() {
            let has_impostor = group.variants.iter().all(|v| v.impostor.is_some());
            let kinds = (group.variants.len(), has_impostor);
            let view = &view.up_to(group.reach);
            // The nearest come first, as they hide the others.
            let seen = group.patches.values().filter(|p| p.is_seen(view, horizon));
            let mut seen: Vec<_> = seen.map(|p| (p.distance(view), p)).collect();
            seen.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, cells) in seen {
                self.shown
                    .choose(cells, kinds, (view, horizon), settings, blend);
            }
            // A shadow map gains nothing from the order.
            let eye = (blend == Blend::Dither).then(|| view.eye());
            for (variant, level, instances) in self.shown.take_buckets(eye) {
                let first = self.shown.instances()[instances.start as usize].pos;
                let near = eye.map_or(0.0, |eye| Vec3::from(first).distance_squared(eye));
                let triangles = group.variants[variant].triangles()[level];
                let plants = instances.end - instances.start;
                stats.plants[level] += plants;
                stats.triangles[level] += u64::from(plants) * u64::from(triangles);
                self.draws.push(Draw {
                    group: number,
                    variant,
                    level,
                    instances,
                    near,
                });
            }
        }
        // Among the meshes of a level, the nearest first, as they hide the others.
        self.draws
            .sort_by(|a, b| (a.level.cmp(&b.level)).then(a.near.total_cmp(&b.near)));
        self.instances.write(device, queue, self.shown.instances());

        stats
    }

    /// Draw it, meshes with `meshes` as [`Self::draw_meshes`] does and impostors with
    /// `impostors`.
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        groups: &[Group],
        looks: &Looks,
        (meshes, impostors): ([&wgpu::RenderPipeline; 2], &wgpu::RenderPipeline),
    ) {
        self.draw_meshes(pass, groups, looks, meshes);

        pass.set_pipeline(impostors);
        pass.set_vertex_buffer(0, self.instances.buffer().slice(..));
        for draw in self.draws.iter().filter(|d| d.level == LEVELS) {
            let variant = &groups[draw.group].variants[draw.variant];
            pass.set_bind_group(2, variant.impostor.as_ref(), &[]);
            pass.draw(0..4, draw.instances.clone());
        }
    }

    /// Draw the meshes, not the impostors: their stems with the first of `pipelines`, the rest
    /// with the second. A shadow map draws all with the second, the highest triangles first.
    pub fn draw_meshes(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        groups: &[Group],
        looks: &Looks,
        [stems, others]: [&wgpu::RenderPipeline; 2],
    ) {
        if self.is_shadow {
            self.draw_part(pass, (groups, looks), others, Part::FromAbove);
        } else {
            self.draw_part(pass, (groups, looks), stems, Part::Stems);
            self.draw_part(pass, (groups, looks), others, Part::Others);
        }
    }

    /// Draw `part` of the meshes with `pipeline`.
    fn draw_part(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (groups, looks): (&[Group], &Looks),
        pipeline: &wgpu::RenderPipeline,
        part: Part,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(1, self.instances.buffer().slice(..));
        let mut bound = None;
        for draw in &self.draws {
            let group = &groups[draw.group];
            let Some(mesh) = group.variants[draw.variant].levels.get(draw.level) else {
                continue;
            };
            if bound != Some(group.look) {
                pass.set_bind_group(2, looks.bind_group(group.look), &[]);
                bound = Some(group.look);
            }
            mesh.draw(pass, draw.instances.clone(), part);
        }
    }

    /// Draw the spots of shade of the impostors with `pipeline`.
    pub fn draw_spots(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        groups: &[Group],
        pipeline: &wgpu::RenderPipeline,
    ) {
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, self.instances.buffer().slice(..));
        for draw in self.draws.iter().filter(|d| d.level == LEVELS) {
            let variant = &groups[draw.group].variants[draw.variant];
            pass.set_bind_group(2, variant.impostor.as_ref(), &[]);
            pass.draw(0..4, draw.instances.clone());
        }
    }
}
