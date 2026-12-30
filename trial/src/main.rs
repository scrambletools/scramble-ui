use half::f16;
use iced_core::renderer::{Headless, Quad, Renderer as _};
use iced_core::{
    Background, Border, Color, Degrees, Font, Pixels, Point, Rectangle, Size, gradient,
};
use iced_graphics::geometry::{self, Renderer as _};

const NEW: &str = include_str!("../../vendor/iced_wgpu/src/shader/color.wgsl");
const OLD: &str = include_str!("../old_wgpu/src/shader/color.wgsl");

const W: u32 = 640;
const H: u32 = 400;

macro_rules! scene {
    ($krate:ident) => {{
        let renderer = pollster::block_on(<$krate::Renderer as Headless>::new(
            Font::DEFAULT,
            Pixels(16.0),
            Some("wgpu"),
        ));
        let mut renderer = renderer.expect("no renderer");
        let r = &mut renderer;
        let all = Rectangle::with_size(Size::new(W as f32, H as f32));
        r.start_layer(all);
        for i in 0..8 {
            let mut fill = gradient::Linear::new(Degrees(i as f32 * 45.0 + 7.0));
            for s in 0..=i {
                let t = s as f32 / 7.0;
                let dim = if i % 2 == 0 { 1.0 } else { 0.03 };
                fill = fill.add_stop(
                    if i == 0 { 0.0 } else { s as f32 / i as f32 },
                    Color::from_rgba(t * dim, (1.0 - t) * dim, (t * 5.0).fract() * dim, 1.0 - t * 0.6),
                );
            }
            r.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new((i % 4) as f32 * 160.0 + 4.0, (i / 4) as f32 * 100.0 + 4.0),
                        Size::new(152.0, 92.0),
                    ),
                    border: Border { radius: 12.0.into(), width: 3.0, color: Color::from_rgba(0.9, 0.2, 0.1, 0.7) },
                    ..Quad::default()
                },
                Background::Gradient(fill.into()),
            );
            let mut frame = $krate::geometry::Frame::new(all);
            let y = 200.0 + (i / 4) as f32 * 100.0;
            let x = (i % 4) as f32 * 160.0;
            let mut mesh = geometry::gradient::Linear::new(Point::new(x, y), Point::new(x + 160.0, y + 70.0));
            for s in 0..=i {
                let t = s as f32 / 7.0;
                mesh = mesh.add_stop(
                    if i == 0 { 0.0 } else { s as f32 / i as f32 },
                    Color::from_rgba(1.0 - t, t * t, (t * 3.0).fract(), 0.3 + t * 0.7),
                );
            }
            geometry::frame::Backend::fill(
                &mut frame,
                &geometry::Path::circle(Point::new(x + 80.0, y + 50.0), 45.0),
                geometry::Fill { style: geometry::Style::Gradient(mesh.into()), ..Default::default() },
            );
            r.draw_geometry(geometry::frame::Backend::into_geometry(frame));
        }
        r.end_layer();
        Headless::screenshot(r, Size::new(W, H), 1.0, Color::WHITE)
    }};
}

fn shader(color: &str) -> String {
    format!(
        "{color}
@group(0) @binding(0) var<storage, read_write> out: array<vec4<u32>>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {{
    let a = id.x;
    let b = a ^ 0xa5a5u;
    out[a] = bitcast<vec4<u32>>(unpack_u32(vec2<u32>((a << 16u) | b, (b << 16u) | a)));
}}"
    )
}

fn compute(device: &wgpu::Device, queue: &wgpu::Queue, color: &str) -> Vec<[u32; 4]> {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(shader(color).into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    let size = 65536 * 16;
    let out = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: out.as_entire_binding() }],
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(1024, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&out, 0, &read, 0, size);
    queue.submit([encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    bytemuck::cast_slice(&read.slice(..).get_mapped_range()).to_vec()
}

fn compare(name: &str, got: &[[u32; 4]]) -> usize {
    let (mut finite, mut special, mut first) = (0, 0, None);
    for (a, row) in got.iter().enumerate() {
        let a = a as u32;
        let b = a ^ 0xa5a5;
        for (half, bits) in [a, b, b, a].into_iter().zip(row) {
            let want = f16::from_bits(half as u16).to_f32();
            let got = f32::from_bits(*bits);
            if want.is_finite() {
                if want.to_bits() != got.to_bits() {
                    finite += 1;
                    first.get_or_insert((half, want, got));
                }
            } else if !(want.is_nan() && got.is_nan() || want == got) {
                special += 1;
            }
        }
    }
    println!("  {name}: {finite} finite values differ {first:x?}, {special} infinities or NaNs differ");
    finite
}

fn save(path: &str, data: &[u8]) {
    let mut e = png::Encoder::new(std::fs::File::create(path).unwrap(), W, H);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(data).unwrap();
}

fn emit() {
    for (name, color) in [("new", NEW), ("old", OLD)] {
        let module = naga::front::wgsl::parse_str(&shader(color)).unwrap();
        let info = naga::valid::Validator::new(Default::default(), naga::valid::Capabilities::empty()).validate(&module);
        println!("naga, no capabilities, {name}: {}", if info.is_ok() { "accepted" } else { "refused" });
        let Ok(info) = info else { continue };
        let mut hlsl = String::new();
        naga::back::hlsl::Writer::new(&mut hlsl, &Default::default(), &Default::default())
            .write(&module, &info, None)
            .unwrap();
        let (msl, _) = naga::back::msl::write_string(&module, &info, &Default::default(), &Default::default()).unwrap();
        std::fs::write("out/new.hlsl", hlsl).unwrap();
        std::fs::write("out/new.metal", msl).unwrap();
    }
}

fn main() {
    std::fs::create_dir_all("out").unwrap();
    emit();
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, ..Default::default() });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).expect("no adapter");
    let info = adapter.get_info();
    let native = adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::SHADER_F16_IN_F32);
    println!("{:?} {} ({} {}), half floats {native}", info.backend, info.name, info.driver, info.driver_info);
    let mut wrong = 0;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    if device.limits().max_compute_workgroups_per_dimension >= 1024 {
        wrong += compare("new", &compute(&device, &queue, NEW));
        if native {
            compare("old", &compute(&device, &queue, OLD));
        }
    } else {
        println!("  no compute");
    }

    let new = scene!(new);
    save("out/new.png", &new);
    if native {
        let old = scene!(old);
        save("out/old.png", &old);
        let differ = new.iter().zip(&old).filter(|(a, b)| a != b).count();
        let most = new.iter().zip(&old).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        println!("  gradients: {differ} of {} bytes differ, by {most} at most", new.len());
        wrong += usize::from(most > 0);
    } else {
        println!("  old renderer: {}", if std::panic::catch_unwind(|| scene!(old)).is_ok() { "works" } else { "crashes" });
    }
    if wrong > 0 {
        std::process::exit(1);
    }
}
