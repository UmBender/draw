//! The Direct3D 11 `Gpu` (T189 AC-1, AC-2, AC-4, AC-6), on WARP with the
//! debug layer when Windows has it. Runs on the Windows CI job only
//! (ADR-T187-7). Pixel reads are exact where the geometry is aligned to
//! pixel edges; a target's rows are stored bottom first, as on GL
//! (ADR-T189-1).

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

mod common {
    pub mod scene;
}

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use common::scene::{SIDE, draw_to_target, pixel, rect};
use draw_gfx::gpu::d3d11::{Adapter, D3d11Gpu, D3d11Options};
use draw_gfx::gpu::{
    Blend, Color, Command, CommandList, Filter, Geometry, Gpu, GpuError, PipelineDesc, TargetDesc,
    TextureDesc, View,
};
use draw_sys::platform::{Platform, RawEvent};
use draw_sys::win32::{Simulated, Win32Platform};

const PATIENCE: Duration = Duration::from_secs(5);

fn warp() -> D3d11Gpu {
    D3d11Gpu::new(D3d11Options {
        warp: true,
        debug: true,
    })
    .unwrap()
}

fn open() -> Win32Platform {
    Win32Platform::open("draw d3d11 test", "draw-d3d11-test").unwrap()
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}

/// Polls until a `Resize` arrives or [`PATIENCE`] runs out.
fn wait_for_resize(platform: &mut Win32Platform) -> bool {
    let deadline = Instant::now() + PATIENCE;
    let mut events = Vec::new();
    while Instant::now() < deadline {
        events.clear();
        platform.poll(&mut events);
        if events.iter().any(|e| matches!(e, RawEvent::Resize(_))) {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Clears the window to `color`.
fn clear_window(gpu: &mut D3d11Gpu, color: Color) {
    let (width, height) = gpu.window_size();
    let mut list = CommandList::<D3d11Gpu>::new();
    list.push(Command::BeginPass {
        target: None,
        view: View {
            width: width as f32,
            height: height as f32,
        },
        clear: Some(color),
    });
    list.push(Command::EndPass);
    gpu.submit(&list).unwrap();
}

/// Whether every pixel of `bytes` is `rgba`.
fn all_pixels(bytes: &[u8], rgba: [u8; 4]) -> bool {
    !bytes.is_empty() && bytes.chunks(4).all(|p| p == rgba)
}

#[test]
fn d3d11_creates_a_device_or_warp() {
    let gpu = D3d11Gpu::new(D3d11Options::default()).unwrap();

    assert!(matches!(gpu.adapter(), Adapter::Hardware | Adapter::Warp));
    assert!(!gpu.debug_layer());
}

#[test]
fn d3d11_warp_when_asked() {
    let gpu = warp();

    assert_eq!(gpu.adapter(), Adapter::Warp);
    // Whether the runner has Graphics Tools, for the task log.
    eprintln!("debug layer: {}", gpu.debug_layer());
}

#[test]
fn d3d11_debug_layer_finds_no_errors() {
    let mut gpu = warp();

    common::scene::assert_triangle_set_reads_back_exactly(&mut gpu);
    let errors = gpu.debug_errors();

    assert_eq!(errors, Vec::<String>::new());
}

#[test]
fn d3d11_texture_write_and_read_back_round_trip() {
    let mut gpu = warp();
    let desc = TextureDesc {
        width: 2,
        height: 2,
        filter: Filter::Nearest,
    };
    let texture = gpu.create_texture(desc, &[1; 16]).unwrap();

    gpu.write_texture(&texture, [1, 0, 1, 1], &[9, 8, 7, 6])
        .unwrap();
    let bytes = gpu.read_texture(&texture).unwrap();

    let mut want = vec![1u8; 16];
    want[4..8].copy_from_slice(&[9, 8, 7, 6]);
    assert_eq!(bytes, want);
}

#[test]
fn d3d11_target_texture_reads_what_was_drawn() {
    let mut gpu = warp();

    common::scene::assert_triangle_set_reads_back_exactly(&mut gpu);
}

#[test]
fn d3d11_msaa_target_resolves() {
    let mut gpu = warp();
    let (vertices, indices) = rect(4.0, 4.0, 12.0, 12.0, [255, 0, 0, 255]);
    let target = gpu
        .create_target(TargetDesc {
            width: SIDE,
            height: SIDE,
            samples: 4,
            filter: Filter::Nearest,
        })
        .unwrap();
    let pipeline = gpu.pipeline(PipelineDesc {
        blend: Blend::Opaque,
    });
    let mut list = CommandList::<D3d11Gpu>::new();
    list.push(Command::BeginPass {
        target: Some(target.clone()),
        view: View {
            width: SIDE as f32,
            height: SIDE as f32,
        },
        clear: Some(Color::rgba(0.0, 0.0, 0.0, 1.0)),
    });
    list.push(Command::Draw {
        pipeline,
        texture: None,
        geometry: Geometry::Inline { vertices, indices },
    });
    list.push(Command::EndPass);

    gpu.submit(&list).unwrap();
    let texture = gpu.target_texture(&target);
    let bytes = gpu.read_texture(&texture).unwrap();

    assert_eq!(pixel(&bytes, 8, 8), [255, 0, 0, 255]);
    assert_eq!(pixel(&bytes, 1, 1), [0, 0, 0, 255]);
}

#[test]
fn d3d11_buffer_geometry_matches_inline() {
    let mut gpu = warp();
    let (vertices, indices) = rect(4.0, 4.0, 12.0, 12.0, [255, 0, 0, 255]);
    let buffer = gpu.create_buffer(&vertices, &indices).unwrap();
    let black = Color::rgba(0.0, 0.0, 0.0, 1.0);

    let inline = draw_to_target(
        &mut gpu,
        black,
        Blend::Opaque,
        Geometry::Inline { vertices, indices },
    );
    let buffered = draw_to_target(
        &mut gpu,
        black,
        Blend::Opaque,
        Geometry::Buffer {
            buffer: buffer.clone(),
            first: 0,
            count: 6,
        },
    );
    let second_triangle = draw_to_target(
        &mut gpu,
        black,
        Blend::Opaque,
        Geometry::Buffer {
            buffer,
            first: 3,
            count: 3,
        },
    );

    assert_eq!(inline, buffered);
    assert_eq!(pixel(&second_triangle, 5, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(&second_triangle, 10, 5), [0, 0, 0, 255]);
}

#[test]
fn d3d11_foreign_handle_is_unknown() {
    let mut first = warp();
    let mut second = warp();
    let desc = TextureDesc {
        width: 1,
        height: 1,
        filter: Filter::Nearest,
    };
    let texture = first.create_texture(desc, &[0; 4]).unwrap();

    let written = second.write_texture(&texture, [0, 0, 1, 1], &[0; 4]);
    let read = second.read_texture(&texture);
    let filtered = second.set_filter(&texture, Filter::Linear);

    assert_eq!(written, Err(GpuError::UnknownHandle));
    assert_eq!(read, Err(GpuError::UnknownHandle));
    assert_eq!(filtered, Err(GpuError::UnknownHandle));
}

#[test]
fn d3d11_bad_sizes_are_errors() {
    let mut gpu = warp();
    let desc = TextureDesc {
        width: 2,
        height: 2,
        filter: Filter::Nearest,
    };
    let texture = gpu.create_texture(desc, &[0; 16]).unwrap();
    let (vertices, _) = rect(0.0, 0.0, 4.0, 4.0, [0; 4]);
    let huge = TextureDesc {
        width: 1 << 24,
        height: 1,
        filter: Filter::Nearest,
    };

    let short = gpu.create_texture(desc, &[0; 15]).err();
    let zero = gpu
        .create_target(TargetDesc {
            width: 0,
            height: 4,
            samples: 1,
            filter: Filter::Nearest,
        })
        .err();
    let outside = gpu.write_texture(&texture, [1, 1, 2, 2], &[0; 16]);
    let index = gpu.create_buffer(&vertices, &[0, 1, 9]).err();
    let too_large = gpu.create_texture(huge, &vec![0; 4 << 24]).err();

    assert_eq!(
        short,
        Some(GpuError::BadPixelData {
            expected: 16,
            got: 15
        })
    );
    assert_eq!(zero, Some(GpuError::BadSize));
    assert_eq!(outside, Err(GpuError::BadSize));
    assert_eq!(index, Some(GpuError::BadSize));
    assert_eq!(too_large, Some(GpuError::BadSize));
}

#[test]
fn d3d11_headless_window_pass_reads_back() {
    let mut gpu = warp();
    gpu.set_window_size((8, 4)).unwrap();
    let (vertices, indices) = rect(0.0, 0.0, 4.0, 2.0, [0, 0, 255, 255]);
    let pipeline = gpu.pipeline(PipelineDesc {
        blend: Blend::Opaque,
    });
    let mut list = CommandList::<D3d11Gpu>::new();
    list.push(Command::BeginPass {
        target: None,
        view: View {
            width: 8.0,
            height: 4.0,
        },
        clear: Some(Color::rgba(1.0, 0.0, 0.0, 1.0)),
    });
    list.push(Command::Draw {
        pipeline,
        texture: None,
        geometry: Geometry::Inline { vertices, indices },
    });
    list.push(Command::EndPass);

    gpu.submit(&list).unwrap();
    let bytes = gpu.read_window().unwrap();

    // The window's rows are read top first.
    assert_eq!(gpu.window_size(), (8, 4));
    assert_eq!(bytes.len(), 8 * 4 * 4);
    assert_eq!(bytes[0..4], [0, 0, 255, 255]);
    assert_eq!(bytes[(3 * 8 + 7) * 4..], [255, 0, 0, 255]);
}

#[test]
fn d3d11_swap_chain_presents_and_resizes() {
    let mut platform = open();
    let size = platform.client_size();
    let mut gpu = D3d11Gpu::for_window(
        platform.handle(),
        size,
        D3d11Options {
            warp: true,
            debug: true,
        },
    )
    .unwrap();

    clear_window(&mut gpu, Color::rgba(0.0, 1.0, 0.0, 1.0));
    let before = gpu.read_window().unwrap();
    gpu.present().unwrap();
    platform.set_logical_size(640, 400);
    let resized = wait_for_resize(&mut platform);
    let new_size = platform.client_size();
    gpu.set_window_size(new_size).unwrap();
    clear_window(&mut gpu, Color::rgba(0.0, 0.0, 1.0, 1.0));
    let after = gpu.read_window().unwrap();
    let presented = gpu.present();

    assert_eq!(gpu.window_size(), new_size);
    assert!(all_pixels(&before, [0, 255, 0, 255]));
    assert_eq!(before.len(), (size.0 * size.1 * 4) as usize);
    assert!(resized, "no resize");
    assert_ne!(new_size, size);
    assert!(all_pixels(&after, [0, 0, 255, 255]));
    assert_eq!(after.len(), (new_size.0 * new_size.1 * 4) as usize);
    assert_eq!(presented, Ok(()));
}

#[test]
fn d3d11_swap_chain_follows_a_dpi_change() {
    let mut platform = open();
    let size = platform.client_size();
    let mut gpu = D3d11Gpu::for_window(
        platform.handle(),
        size,
        D3d11Options {
            warp: true,
            debug: true,
        },
    )
    .unwrap();
    let dpi = if platform.dpi() == 192 { 96 } else { 192 };

    platform.simulate(Simulated::DpiChanged(dpi));
    let resized = wait_for_resize(&mut platform);
    let new_size = platform.client_size();
    gpu.set_window_size(new_size).unwrap();
    clear_window(&mut gpu, Color::rgba(1.0, 1.0, 1.0, 1.0));
    let presented = gpu.present();

    assert!(resized, "no resize");
    assert_eq!(gpu.window_size(), new_size);
    assert_eq!(presented, Ok(()));
}

#[test]
fn d3d11_frame_latency_wait_paces_frames() {
    let mut platform = open();
    let mut gpu = D3d11Gpu::for_window(
        platform.handle(),
        platform.client_size(),
        D3d11Options {
            warp: true,
            debug: true,
        },
    )
    .unwrap();
    let handle = gpu.frame_latency_handle().unwrap();
    platform.set_frame_latency_handle(Some(handle)).unwrap();

    // At most one frame queued: the first wait is free, a second one with
    // no present in between waits for the platform's bound.
    let first = Instant::now();
    block_on(platform.next_frame());
    let free = first.elapsed();
    let second = Instant::now();
    block_on(platform.next_frame());
    let blocked = second.elapsed();
    // Frames that present are paced, not blocked.
    let start = Instant::now();
    for _ in 0..5 {
        clear_window(&mut gpu, Color::rgba(0.0, 0.0, 0.0, 1.0));
        gpu.present().unwrap();
        block_on(platform.next_frame());
    }
    let five = start.elapsed();

    assert_eq!(gpu.maximum_frame_latency(), Some(1));
    assert!(platform.waits_on_frame_latency());
    assert!(free < Duration::from_millis(500), "{free:?}");
    assert!(blocked >= Duration::from_millis(500), "{blocked:?}");
    assert!(five < PATIENCE, "{five:?}");
}

/// Presents as the frame loop does: through the trait, not the method of
/// [`D3d11Gpu`] with the same name (T218).
fn trait_present<G: Gpu>(gpu: &mut G) -> Result<(), GpuError> {
    gpu.present()
}

/// The latency handle as the frame loop reads it.
fn trait_handle<G: Gpu>(gpu: &G) -> Option<usize> {
    gpu.frame_latency_handle()
}

/// Resizes the swap chain as the frame loop does.
fn trait_resize<G: Gpu>(gpu: &mut G, size: (u32, u32)) -> Result<(), GpuError> {
    gpu.resize_window(size)
}

#[test]
fn win32_turn_without_present_does_not_block() {
    let mut platform = open();
    let (width, height) = platform.client_size();
    let mut gpu = D3d11Gpu::for_window(
        platform.handle(),
        (width, height),
        D3d11Options {
            warp: true,
            debug: true,
        },
    )
    .unwrap();
    let handle = trait_handle(&gpu);
    let smaller = (width / 2, height / 2);

    // The frames of the loop: resize, draw, present, wait.
    platform.pace_frames(handle);
    let paced = platform.waits_on_frame_latency();
    let start = Instant::now();
    for _ in 0..5 {
        trait_resize(&mut gpu, smaller).unwrap();
        clear_window(&mut gpu, Color::rgba(0.0, 0.0, 0.0, 1.0));
        trait_present(&mut gpu).unwrap();
        block_on(platform.next_frame());
    }
    let presented = start.elapsed();
    // Turns that present nothing: the loop takes the handle away.
    platform.pace_frames(None);
    let timed = platform.waits_on_frame_latency();
    let start = Instant::now();
    for _ in 0..5 {
        block_on(platform.next_frame());
    }
    let silent = start.elapsed();

    assert!(handle.is_some());
    assert_eq!(gpu.window_size(), smaller);
    assert!(paced);
    assert!(!timed);
    // One blocked wait alone takes a second.
    assert!(presented < Duration::from_secs(3), "{presented:?}");
    assert!(silent < Duration::from_millis(900), "{silent:?}");
}

#[test]
fn d3d11_device_loss_recreates_the_device() {
    let mut gpu = warp();
    let desc = TextureDesc {
        width: 1,
        height: 1,
        filter: Filter::Nearest,
    };
    let old = gpu.create_texture(desc, &[0; 4]).unwrap();

    gpu.simulate_device_loss();
    let lost = gpu.submit(&CommandList::new());
    let told = gpu.take_device_lost();
    let told_again = gpu.take_device_lost();
    let stale = gpu.read_texture(&old);

    assert_eq!(lost, Err(GpuError::DeviceLost));
    assert!(told);
    assert!(!told_again);
    assert_eq!(stale, Err(GpuError::UnknownHandle));
    common::scene::assert_triangle_set_reads_back_exactly(&mut gpu);
}
