//! Pipelines for whatever target the toolkit draws to.

use game_toolkit::prelude::{CustomPass, Graphics, MATERIAL_WGSL, wgpu};

use super::grass::Lawns;
use super::mesh::{INSTANCE, VERTEX};

/// What all shaders share.
const COMMON_WGSL: &str = concat!(
    include_str!("../shaders/canopy.wgsl"),
    include_str!("../shaders/common.wgsl")
);
/// The shader for stems, leaves and moss.
const PLANT_WGSL: &str = include_str!("../shaders/plant.wgsl");
/// Directions of views.
const HEMI_WGSL: &str = include_str!("../shaders/hemi.wgsl");
/// The shader for impostors.
const IMPOSTOR_WGSL: &str = include_str!("../shaders/impostor.wgsl");
/// The shader that takes the pictures for impostors.
pub(super) const BAKE_WGSL: [&str; 5] = [
    MATERIAL_WGSL,
    COMMON_WGSL,
    HEMI_WGSL,
    PLANT_WGSL,
    include_str!("../shaders/bake.wgsl"),
];
/// Random numbers.
const HASH_WGSL: &str = include_str!("../shaders/hash.wgsl");
/// The shader for grass.
const GRASS_WGSL: &str = include_str!("../shaders/grass.wgsl");
/// Where grass grows, shared with the floor.
const LAWN_WGSL: &str = include_str!("../shaders/lawn.wgsl");

/// The faces of stems that the camera never sees: those turned away from it, as stems are closed
/// tubes.
const STEM_FACE: Option<wgpu::Face> = Some(wgpu::Face::Back);

/// What a pipeline has to match.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Target {
    /// Colour format.
    format: wgpu::TextureFormat,
    /// Samples per pixel.
    samples: u32,
    /// Depth format.
    depth: wgpu::TextureFormat,
    /// Whether nearer is greater.
    reversed_z: bool,
}

/// One of the programs for the GPU.
struct Program {
    /// The compiled shader.
    shader: wgpu::ShaderModule,
    /// The entry points for vertices and fragments.
    entries: [&'static str; 2],
    /// The entry point for fragments that fade a sample at a time, for targets with several.
    masked: Option<&'static str>,
    /// The bind groups: camera, scene, species.
    layout: wgpu::PipelineLayout,
    /// Whether alpha makes the outline, not triangles.
    is_cut_out: bool,
    /// Whether it darkens what is there, without depth of its own.
    is_shade: bool,
    /// What the vertices form.
    topology: wgpu::PrimitiveTopology,
    /// The vertex buffers.
    buffers: Vec<Option<wgpu::VertexBufferLayout<'static>>>,
}

impl Program {
    /// Compile `parts` after the toolkit's code. `species` and `canopy` are the layouts of bind
    /// groups 2 and 3.
    fn new(
        gfx: &Graphics,
        parts: &[&str],
        entries: [&'static str; 2],
        [species, canopy]: [&wgpu::BindGroupLayout; 2],
        buffers: Vec<Option<wgpu::VertexBufferLayout<'static>>>,
    ) -> Self {
        let device = gfx.device();
        let source = [&[MATERIAL_WGSL, COMMON_WGSL], parts].concat().concat();

        Self {
            shader: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(entries[0]),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            }),
            entries,
            masked: match entries[1] {
                "fs_plant" => Some("fs_plant_masked"),
                "fs_impostor" => Some("fs_impostor_masked"),
                _ => None,
            },
            is_cut_out: !matches!(entries[0], "vs_grass" | "vs_spot"),
            is_shade: entries[0] == "vs_spot",
            // Without indices, there are just the four corners of a card.
            topology: if matches!(entries[0], "vs_impostor" | "vs_spot") {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            layout: device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entries[0]),
                bind_group_layouts: &[
                    Some(gfx.camera_bind_group_layout()),
                    Some(gfx.scene_bind_group_layout()),
                    Some(species),
                    Some(canopy),
                ],
                immediate_size: 0,
            }),
            buffers,
        }
    }

    /// The pipeline for `target`, which fades a sample at a time if it has several and `masks`,
    /// and leaves out the triangles that face `cull`.
    fn pipeline(
        &self,
        device: &wgpu::Device,
        target: Target,
        masks: bool,
        cull: Option<wgpu::Face>,
    ) -> wgpu::RenderPipeline {
        let [vertex, fragment] = self.entries;
        let fragment = match self.masked {
            Some(masked) if masks && target.samples > 1 => masked,
            _ => fragment,
        };
        self.build(
            device,
            (&self.layout, cull),
            [vertex, fragment],
            &depth_state(target, !self.is_shade),
            multisample(target, self.is_cut_out),
            &[Some(wgpu::ColorTargetState {
                format: target.format,
                blend: self.is_shade.then_some(MULTIPLY),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        )
    }

    /// The pipelines for a depth prepass with `fs_plant_depth` and for shading after it, on a
    /// target with one sample. Leaves cut out with `discard`, which keeps the GPU from testing
    /// depth before shading; so each hidden leaf would be shaded in full without the prepass.
    /// Both leave out the triangles that face `cull`.
    fn prepass(
        &self,
        device: &wgpu::Device,
        target: Target,
        cull: Option<wgpu::Face>,
    ) -> [wgpu::RenderPipeline; 2] {
        let [vertex, fragment] = self.entries;
        let color = wgpu::ColorTargetState {
            format: target.format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        };
        let depth = self.build(
            device,
            (&self.layout, cull),
            [vertex, "fs_plant_depth"],
            &depth_state(target, true),
            multisample(target, self.is_cut_out),
            &[Some(wgpu::ColorTargetState {
                write_mask: wgpu::ColorWrites::empty(),
                ..color.clone()
            })],
        );
        let shade = self.build(
            device,
            (&self.layout, cull),
            [vertex, fragment],
            &wgpu::DepthStencilState {
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Equal),
                ..depth_state(target, false)
            },
            multisample(target, self.is_cut_out),
            &[Some(color)],
        );

        [depth, shade]
    }

    /// The pipeline for shadow maps, with other entry points. `species` is the layout of bind
    /// group 2.
    fn shadow_pipeline(
        &self,
        gfx: &Graphics,
        entries: [&'static str; 2],
        species: &wgpu::BindGroupLayout,
    ) -> wgpu::RenderPipeline {
        let layout = gfx
            .device()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entries[0]),
                bind_group_layouts: &[
                    Some(gfx.camera_bind_group_layout()),
                    Some(gfx.shadow_scene_bind_group_layout()),
                    Some(species),
                ],
                immediate_size: 0,
            });

        self.build(
            gfx.device(),
            (&layout, None),
            entries,
            &gfx.shadow_depth_stencil(),
            wgpu::MultisampleState::default(),
            &[],
        )
    }

    /// A pipeline with `layout`, the given entry points and outputs, that leaves out the
    /// triangles that face `cull`.
    fn build(
        &self,
        device: &wgpu::Device,
        (layout, cull): (&wgpu::PipelineLayout, Option<wgpu::Face>),
        entries: [&'static str; 2],
        depth: &wgpu::DepthStencilState,
        multisample: wgpu::MultisampleState,
        targets: &[Option<wgpu::ColorTargetState>],
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entries[0]),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &self.shader,
                entry_point: Some(entries[0]),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &self.buffers,
            },
            // Leaves and blades have two sides.
            primitive: wgpu::PrimitiveState {
                topology: self.topology,
                cull_mode: cull,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: Some(depth.clone()),
            multisample,
            fragment: Some(wgpu::FragmentState {
                module: &self.shader,
                entry_point: Some(entries[1]),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets,
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// The layouts of bind group 2.
pub(super) struct Layouts<'a> {
    /// For stems, leaves and moss.
    pub plants: &'a wgpu::BindGroupLayout,
    /// For grass.
    pub grass: &'a wgpu::BindGroupLayout,
    /// For impostors.
    pub impostors: &'a wgpu::BindGroupLayout,
    /// The map of crowns, bind group 3 of all.
    pub canopy: &'a wgpu::BindGroupLayout,
}

/// The pipelines for a target.
#[derive(Clone)]
pub(super) struct Set {
    /// For the depth of stems, leaves and moss before [`Self::plants`], if the target has one
    /// sample. With several, alpha to coverage blends the edges of leaves, which needs their
    /// depth tested as they are shaded. For stems and for the rest, as [`Self::plants`].
    pub plant_depth: Option<[wgpu::RenderPipeline; 2]>,
    /// For stems, leaves and moss; only where [`Self::plant_depth`] left their depth, if it is
    /// there. The first for stems, which are closed tubes: the faces turned away from the camera
    /// are left out. The second for leaves and moss, which show both sides.
    pub plants: [wgpu::RenderPipeline; 2],
    /// For grass.
    pub grass: wgpu::RenderPipeline,
    /// For impostors.
    pub impostors: wgpu::RenderPipeline,
    /// For the spots of shade of impostors.
    pub spots: wgpu::RenderPipeline,
}

/// The pipelines made so far. A frame can have an HDR or an sRGB target.
pub(super) struct Pipelines {
    /// The program for stems, leaves and moss.
    plants: Program,
    /// The program for grass.
    grass: Program,
    /// The program for impostors.
    impostors: Program,
    /// The program for the spots of shade of impostors.
    spots: Program,
    /// The pipelines for shadow maps: for plants and for impostors.
    shadows: [wgpu::RenderPipeline; 2],
    /// The pipelines with their targets.
    made: Vec<(Target, Set)>,
    /// Whether fragments may say which samples they cover: not in WebGL2, which lacks
    /// `OES_sample_variables`.
    masks: bool,
}

impl Pipelines {
    /// Compile the shaders.
    pub fn new(gfx: &Graphics, layouts: &Layouts<'_>) -> Self {
        let meshes = vec![Some(VERTEX), Some(INSTANCE)];
        let tiles = vec![Some(Lawns::INSTANCE)];
        let cards = vec![Some(INSTANCE)];
        let plants = ["vs_plant", "fs_plant"];
        let grass = ["vs_grass", "fs_grass"];
        let impostors = ["vs_impostor", "fs_impostor"];

        let canopy = layouts.canopy;
        let plants = Program::new(gfx, &[PLANT_WGSL], plants, [layouts.plants, canopy], meshes);
        let impostors = Program::new(
            gfx,
            &[HEMI_WGSL, IMPOSTOR_WGSL],
            impostors,
            [layouts.impostors, canopy],
            cards,
        );

        Self {
            shadows: [
                plants.shadow_pipeline(gfx, ["vs_plant_shadow", "fs_plant_shadow"], layouts.plants),
                impostors.shadow_pipeline(
                    gfx,
                    ["vs_impostor_shadow", "fs_impostor_shadow"],
                    layouts.impostors,
                ),
            ],
            spots: Program::new(
                gfx,
                &[HEMI_WGSL, IMPOSTOR_WGSL],
                ["vs_spot", "fs_spot"],
                [layouts.impostors, canopy],
                vec![Some(INSTANCE)],
            ),
            plants,
            impostors,
            grass: Program::new(
                gfx,
                &[HASH_WGSL, LAWN_WGSL, GRASS_WGSL],
                grass,
                [layouts.grass, canopy],
                tiles,
            ),
            made: Vec::new(),
            masks: gfx.backend() != wgpu::Backend::Gl,
        }
    }

    /// The pipelines for shadow maps: for plants and for impostors.
    pub const fn shadows(&self) -> [&wgpu::RenderPipeline; 2] {
        let [plants, impostors] = &self.shadows;

        [plants, impostors]
    }

    /// The pipelines for the target of `pass`, which has a depth buffer.
    pub fn get(&mut self, pass: &CustomPass<'_>) -> Set {
        let target = Target {
            format: pass.format(),
            samples: pass.multisample().count,
            depth: pass
                .depth_stencil()
                .map_or(wgpu::TextureFormat::Depth32Float, |d| d.format),
            reversed_z: pass.reversed_z(),
        };
        if let Some((_, set)) = self.made.iter().find(|(t, _)| *t == target) {
            return set.clone();
        }

        let (plant_depth, plants) = if target.samples == 1 {
            let [[depth_stems, stems], [depth, shade]] =
                [STEM_FACE, None].map(|cull| self.plants.prepass(pass.device, target, cull));
            (Some([depth_stems, depth]), [stems, shade])
        } else {
            let pipeline = |cull| self.plants.pipeline(pass.device, target, self.masks, cull);
            (None, [pipeline(STEM_FACE), pipeline(None)])
        };
        let set = Set {
            plant_depth,
            plants,
            grass: self.grass.pipeline(pass.device, target, self.masks, None),
            impostors: self
                .impostors
                .pipeline(pass.device, target, self.masks, None),
            spots: self.spots.pipeline(pass.device, target, self.masks, None),
        };
        self.made.push((target, set.clone()));

        set
    }
}

/// Multiplies what is there with the colour of the fragment.
const MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::Src,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent::OVER,
};

/// The depth test for `target`, which writes depth if `writes`. The pass's own state neither tests
/// nor writes depth.
fn depth_state(target: Target, writes: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: target.depth,
        depth_write_enabled: Some(writes),
        depth_compare: Some(if target.reversed_z {
            wgpu::CompareFunction::Greater
        } else {
            wgpu::CompareFunction::Less
        }),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

/// The samples of `target`. With several, alpha decides how many of them a leaf covers, which
/// gives smooth edges.
fn multisample(target: Target, is_cut_out: bool) -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: target.samples,
        mask: !0,
        alpha_to_coverage_enabled: is_cut_out && target.samples > 1,
    }
}

/// A render pass on the target of `pass` that keeps what is there.
pub(super) fn begin<'a>(pass: &'a mut CustomPass<'_>) -> wgpu::RenderPass<'a> {
    pass.begin_render_pass("fauna.plants")
}
