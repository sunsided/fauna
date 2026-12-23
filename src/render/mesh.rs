//! Buffers.

use std::marker::PhantomData;
use std::ops::Range;

use bytemuck::Pod;
use game_toolkit::prelude::wgpu::{self, util::DeviceExt};

use super::Instance;
use crate::math::count;
use crate::mesh::{KIND_STEM, PlantMesh, Vertex};

/// The layout of [`Vertex`].
pub(super) const VERTEX: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: size_of::<Vertex>() as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Snorm8x4,
        2 => Unorm16x2,
        3 => Unorm8x4,
        4 => Unorm8x4,
    ],
};

/// The layout of [`Instance`].
pub(super) const INSTANCE: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: size_of::<Instance>() as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![5 => Float32x4, 6 => Float32x4],
};

/// Which triangles of a [`GpuMesh`] to draw, in which order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The stems.
    Stems,
    /// The leaves and moss.
    Others,
    /// All, the highest first.
    FromAbove,
}

/// A mesh on the GPU.
pub(super) struct GpuMesh {
    /// Vertices and indices, unless the mesh is empty. The indices are there twice: the stems
    /// before the rest, and all with the highest triangles first.
    buffers: Option<(wgpu::Buffer, wgpu::Buffer)>,
    /// Number of indices, of one of the two orders.
    indices: u32,
    /// Number of indices of stems, at the start.
    stems: u32,
}

impl GpuMesh {
    /// Upload `mesh`.
    pub fn new(device: &wgpu::Device, mesh: &PlantMesh) -> Self {
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let (stems, others) = stems_first(mesh);
        let indices = [&stems[..], &others, &highest_first(mesh)].concat();
        let buffers = (!mesh.indices.is_empty()).then(|| {
            (
                buffer(
                    "fauna.vertices",
                    bytemuck::cast_slice(&mesh.vertices),
                    wgpu::BufferUsages::VERTEX,
                ),
                buffer(
                    "fauna.indices",
                    bytemuck::cast_slice(&indices),
                    wgpu::BufferUsages::INDEX,
                ),
            )
        });

        Self {
            buffers,
            indices: count(mesh.indices.len()),
            stems: count(stems.len()),
        }
    }

    /// Number of triangles.
    pub const fn triangles(&self) -> u32 {
        self.indices / 3
    }

    /// Draw `instances` of its `part`.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, instances: Range<u32>, part: Part) {
        let range = match part {
            Part::Stems => 0..self.stems,
            Part::Others => self.stems..self.indices,
            Part::FromAbove => self.indices..self.indices * 2,
        };
        if let Some((vertices, indices)) = &self.buffers
            && !range.is_empty()
        {
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(range, 0, instances);
        }
    }
}

/// The indices of the stems of `mesh`, and of the rest, each in the order of the mesh.
fn stems_first(mesh: &PlantMesh) -> (Vec<u32>, Vec<u32>) {
    let is_stem = |t: &&[u32; 3]| mesh.vertices[t[0] as usize].normal[3] == KIND_STEM;
    let (stems, others): (Vec<&[u32; 3]>, Vec<_>) =
        mesh.indices.as_chunks::<3>().0.iter().partition(is_stem);
    let flat = |triangles: Vec<&[u32; 3]>| triangles.into_iter().flatten().copied().collect();

    (flat(stems), flat(others))
}

/// The indices of `mesh`, with the triangles that reach highest first. Seen from the sun, which
/// is mostly above, the top of a crown then hides the leaves below it before they are drawn: the
/// GPU rejects their pixels early, although leaves are cut out with `discard`. In a forest, that
/// takes a third off the finest shadow map.
fn highest_first(mesh: &PlantMesh) -> Vec<u32> {
    let top = |t: &[u32; 3]| {
        t.iter()
            .map(|&i| mesh.vertices[i as usize].pos[1])
            .fold(f32::MIN, f32::max)
    };
    let mut triangles: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
    triangles.sort_by(|a, b| top(b).total_cmp(&top(a)));

    triangles.concat()
}

/// A vertex buffer for instances that gets larger when it has to.
pub(super) struct GrowBuffer<T> {
    /// The buffer.
    buffer: wgpu::Buffer,
    /// Its name.
    label: &'static str,
    /// What is in it.
    kind: PhantomData<T>,
}

impl<T: Pod> GrowBuffer<T> {
    /// An empty buffer.
    pub fn new(device: &wgpu::Device, label: &'static str) -> Self {
        Self {
            buffer: Self::create(device, label, 256),
            label,
            kind: PhantomData,
        }
    }

    /// A buffer for `n` instances.
    fn create(device: &wgpu::Device, label: &str, n: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (n * size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Replace the contents.
    pub fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, instances: &[T]) {
        let bytes: &[u8] = bytemuck::cast_slice(instances);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = Self::create(device, self.label, instances.len().next_power_of_two());
        }
        queue.write_buffer(&self.buffer, 0, bytes);
    }

    /// The buffer to draw with.
    pub const fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }
}
