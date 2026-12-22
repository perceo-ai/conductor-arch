//! Rendering a runtime to a PNG on the CPU: no GPU, no display server, the
//! same pixels on a laptop and on CI.

use std::path::{Path, PathBuf};

use rune::render::cpu_boot::{CpuPainter, Scene, Target, attach_text};
use rune::{RendererKind, Runtime};

use crate::state::AppState;

/// Where snapshots are written: `crates/rune-desktop/target/rune-snapshots/`.
pub(super) fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("rune-snapshots")
}

/// Switch the runtime to the CPU renderer. Call once, before the first frame.
pub(super) fn prepare(runtime: &mut Runtime<AppState>) {
    runtime.set_renderer_kind(RendererKind::Cpu);
    attach_text(&mut runtime.text.atlas);
}

/// Paint the runtime's current frame. Returns straight RGBA bytes and the
/// size in device pixels.
pub(super) fn paint(runtime: &mut Runtime<AppState>) -> (Vec<u8>, (u32, u32)) {
    let (width, height) = runtime.viewport();
    let scale = runtime.env().scale;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = (
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    );
    let mut painter = CpuPainter::new(1);
    painter.fill_masks(&mut runtime.text.atlas);
    let mut pixels = vec![0_u8; size.0 as usize * size.1 as usize * 4];
    let scene = Scene::new(
        &runtime.instances,
        &runtime.text.atlas,
        &runtime.images,
        size,
        runtime.clear_color(),
    )
    .srgb_blend(true)
    .fade_stops(runtime.fade_stops());
    // Scrolled and clipped content is placed through these; without them a
    // long list inside a dialog paints past the dialog's edge.
    let nodes = runtime.spatial_nodes();
    let scene = if nodes.is_empty() {
        scene
    } else {
        scene.spatial_nodes(nodes)
    };
    painter
        .paint(&scene, &mut Target::new(&mut pixels, size.0, size.1))
        .expect("the CPU painter cannot draw this frame; avoid blur and shader effects");
    // The painter writes BGRA; PNG wants RGBA. The window background is
    // opaque, so premultiplied and straight alpha are the same bytes.
    for texel in pixels.as_chunks_mut::<4>().0 {
        texel.swap(0, 2);
    }
    (pixels, size)
}

/// Write RGBA bytes as `<name>.png` in the snapshot directory.
pub(super) fn write(name: &str, pixels: &[u8], size: (u32, u32)) -> PathBuf {
    let path = directory().join(format!("{name}.png"));
    rune::render::write_png(&path, size.0, size.1, pixels)
        .unwrap_or_else(|error| panic!("could not write {}: {error}", path.display()));
    path
}
