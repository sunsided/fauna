//! The hash on the GPU gives the same numbers as the one on the CPU. Skips without a GPU, unless
//! `GPU_TESTS_REQUIRED` is set.
#![cfg(all(feature = "toolkit", not(target_arch = "wasm32")))]

use fauna::Seed;
use fauna::seed::Key;
use game_toolkit::prelude::wgpu::{self, util::DeviceExt};

/// Number of hashes to compare.
const COUNT: u32 = 4096;

/// A device without a window, or `None` without a usable GPU.
fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    let instance = wgpu::Instance::new(descriptor);
    let options = wgpu::RequestAdapterOptions::default();
    let found = pollster::block_on(async {
        let adapter = instance.request_adapter(&options).await.ok()?;
        adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .ok()
    });
    assert!(
        found.is_some() || std::env::var_os("GPU_TESTS_REQUIRED").is_none(),
        "no usable GPU"
    );

    found
}

/// A compute shader that writes `body` to `out[i]`.
fn shader(device: &wgpu::Device, body: &str) -> wgpu::ShaderModule {
    let source = format!(
        "{}
        @group(0) @binding(0) var<storage, read_write> out: array<u32>;
        @compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
            let i = id.x;
            out[i] = {body};
        }}",
        include_str!("../src/shaders/hash.wgsl")
    );

    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(source.into()),
    })
}

/// What `body`, WGSL for `out[i]`, gives for each `i`.
fn run(device: &wgpu::Device, queue: &wgpu::Queue, body: &str) -> Vec<u32> {
    let module = shader(device, body);
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: None,
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let contents = vec![0; fauna::math::index(COUNT) * 4];
    let buffer = |usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &contents,
            usage,
        })
    };
    let out = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
    let readable = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: out.as_entire_binding(),
        }],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
    pass.set_pipeline(&pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.dispatch_workgroups(COUNT / 64, 1, 1);
    drop(pass);
    encoder.copy_buffer_to_buffer(&out, 0, &readable, 0, out.size());
    queue.submit([encoder.finish()]);
    readable.slice(..).map_async(wgpu::MapMode::Read, |result| {
        result.expect("the buffer can be read");
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the GPU finishes");
    let view = readable
        .slice(..)
        .get_mapped_range()
        .expect("the buffer is mapped");

    view.as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect()
}

#[test]
fn the_gpu_hashes_like_the_cpu() {
    let Some((device, queue)) = device() else {
        return;
    };
    let hashes = run(&device, &queue, "mix_key(pcg(i), i * 77u + 5u)");
    for (i, hash) in (0..COUNT).zip(hashes) {
        assert_eq!(hash, Key::new(Seed(i)).child(i * 77 + 5).bits(), "hash {i}");
    }
}

#[test]
fn the_gpu_makes_noise_like_the_cpu() {
    let Some((device, queue)) = device() else {
        return;
    };
    // Points on both sides of zero, on and between the cells, as `vec2(x, y)` of `i`.
    let at = "vec2<f32>(f32(i % 64u) * 0.37 - 11.0, f32(i / 64u) * 0.41 - 13.0)";
    let noise = run(
        &device,
        &queue,
        &format!("bitcast<u32>(noise2(pcg(7u), {at}))"),
    );
    let key = Key::new(Seed(7));
    for (i, bits) in (0..COUNT).zip(noise) {
        let p = glam::Vec2::new(
            fauna::math::float(i % 64) * 0.37 - 11.0,
            fauna::math::float(i / 64) * 0.41 - 13.0,
        );
        let (gpu, cpu) = (f32::from_bits(bits), key.noise2(p));
        assert!(
            (gpu - cpu).abs() < 1e-5,
            "noise at {p}: {gpu} on the GPU, {cpu} on the CPU"
        );
    }
}
