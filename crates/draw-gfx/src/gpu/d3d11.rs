//! The [`Gpu`](super::Gpu) over Direct3D 11 (ADR-T187-1, ADR-T189-1).

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{Camera, GpuError, View};

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn device_removed_hresults_map_to_device_lost() {
        let lost = [0x887A_0005_u32, 0x887A_0006, 0x887A_0007, 0x887A_0020];
        let out_of_memory = 0x8007_000E_u32.cast_signed();

        for code in lost.map(u32::cast_signed) {
            assert!(is_device_lost(code), "{code:#x}");
            assert_eq!(error_of(code, "Present"), GpuError::DeviceLost);
        }
        assert!(!is_device_lost(out_of_memory));
        assert_eq!(
            error_of(out_of_memory, "CreateTexture2D"),
            GpuError::Backend("CreateTexture2D: HRESULT 0x8007000E".to_owned())
        );
    }

    #[test]
    fn target_passes_flip_y() {
        let view = View {
            width: 8.0,
            height: 4.0,
        };
        let camera = Camera {
            origin: [1.0, 2.0],
            scale: 3.0,
        };

        let constants = frame_constants(view, camera, true);

        assert!(close(
            &constants,
            &[8.0, 4.0, 1.0, 2.0, 3.0, -1.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn window_passes_do_not_flip() {
        let view = View {
            width: 8.0,
            height: 4.0,
        };

        let constants = frame_constants(view, Camera::IDENTITY, false);

        assert!(close(
            &constants,
            &[8.0, 4.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]
        ));
    }

    #[test]
    fn shader_table_names_every_hlsl_file() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
        let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".hlsl").map(str::to_owned)
            })
            .collect();
        on_disk.sort();

        let mut named: Vec<String> = SHADERS.iter().map(|s| s.stem.to_owned()).collect();
        named.sort();

        assert_eq!(named, on_disk);
        for shader in SHADERS {
            let bytecode = dir.join(format!("{}.dxbc", shader.stem));
            assert!(bytecode.is_file(), "{} is not checked in", bytecode.display());
        }
    }
}
