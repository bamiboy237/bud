use crate::theme::Theme;
use rune::{El, ElementShader, ImageFilter, Pixels, ShaderSpec};
use std::{io::Read, sync::OnceLock};

const OPTIONS: [(&str, &str); 10] = [
    ("Plain", "plain"),
    ("Bayer", "bayer"),
    ("Dithering", "dithering"),
    ("Grain Gradient", "grain-gradient"),
    ("Neuro Noise", "neuro-noise"),
    ("Warp", "warp"),
    ("Waves", "waves"),
    ("Dot Orbit", "dot-orbit"),
    ("Mesh Gradient", "mesh-gradient"),
    ("Voronoi", "voronoi"),
];

const SHADERS: [&str; 8] = [
    include_str!("../../assets/paper-shaders/dithering.wgsl"),
    include_str!("../../assets/paper-shaders/grain-gradient.wgsl"),
    include_str!("../../assets/paper-shaders/neuro-noise.wgsl"),
    include_str!("../../assets/paper-shaders/warp.wgsl"),
    include_str!("../../assets/paper-shaders/waves.wgsl"),
    include_str!("../../assets/paper-shaders/dot-orbit.wgsl"),
    include_str!("../../assets/paper-shaders/mesh-gradient.wgsl"),
    include_str!("../../assets/paper-shaders/voronoi.wgsl"),
];
const WIDTH: u32 = 256;
const HEIGHT: u32 = 144;
const MASK_LEN: usize = (WIDTH * HEIGHT) as usize;
const MASKS: &[u8] = include_bytes!("../../assets/paper-shaders/masks.zlib");

pub fn valid(key: &str) -> bool {
    OPTIONS.iter().any(|(_, id)| *id == key)
}

fn shader(mode: usize) -> &'static ShaderSpec {
    static SPECS: [OnceLock<ShaderSpec>; 8] = [const { OnceLock::new() }; 8];
    SPECS[mode].get_or_init(|| ShaderSpec::new(SHADERS[mode]))
}

fn static_masks() -> &'static [u8] {
    static DATA: OnceLock<Vec<u8>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut bytes = Vec::new();
        flate2::read::ZlibDecoder::new(MASKS)
            .read_to_end(&mut bytes)
            .expect("embedded shader masks");
        assert_eq!(bytes.len(), MASK_LEN * SHADERS.len());
        bytes
    })
}

fn fallback(mode: usize) -> &'static Pixels {
    static FALLBACKS: [OnceLock<Pixels>; 8] = [const { OnceLock::new() }; 8];
    FALLBACKS[mode].get_or_init(|| {
        let rgba = static_masks()[mode * MASK_LEN..(mode + 1) * MASK_LEN]
            .iter()
            .flat_map(|a| [255, 255, 255, *a])
            .collect::<Vec<_>>();
        Pixels::from_rgba(WIDTH, HEIGHT, rgba)
    })
}

pub(super) fn surface(id: &str, t: Theme, preview: bool) -> Option<El> {
    if id == "plain" || id == "bayer" || !valid(id) {
        return None;
    }
    let mode = OPTIONS.iter().position(|(_, key)| *key == id)? - 2;
    let tint = t.ink.alpha(if preview {
        0.19
    } else if t.dark {
        0.060
    } else {
        0.045
    });
    let base = rune::el()
        .key(format!("pattern-{id}"))
        .pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .pixels(fallback(mode))
        .image_filter(if id == "dithering" {
            ImageFilter::Nearest
        } else {
            ImageFilter::Linear
        })
        .pixels_tint(tint);
    if t.reduced_motion || t.solid {
        Some(base)
    } else {
        Some(
            base.shader(
                ElementShader::new(shader(mode))
                    .clock(!preview && id != "waves")
                    .uniform_color(tint),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use std::collections::HashSet;
    use std::hash::{DefaultHasher, Hash, Hasher};

    #[test]
    #[ignore = "requires native GPU"]
    fn gpu_capture_paper_masks() {
        fn view(mode: &usize, _: &mut rune::Cx<usize>) -> El {
            rune::el()
                .size(WIDTH as f32, HEIGHT as f32)
                .fill(rune::Color::BLACK)
                .children([rune::el()
                    .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                    .fill(rune::Color::WHITE)
                    .shader(
                        ElementShader::new(shader(*mode))
                            .clock(false)
                            .uniform_color(rune::Color::WHITE),
                    )])
        }
        let gpu = Gpu::test_headless().expect("native GPU");
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, WIDTH, HEIGHT);
        let mut data = Vec::new();
        let mut hashes = HashSet::new();
        for (mode, (_, id)) in OPTIONS.iter().skip(2).enumerate() {
            let mut rt = rune::Runtime::new(
                mode,
                view,
                (WIDTH as f32, HEIGHT as f32),
                rune::Env::default(),
            );
            rt.frame(0.);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, &mut rt);
            let rgba = target.read(&gpu.device);
            let mask: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|px| px[0]).collect();
            let low = *mask.iter().min().unwrap();
            let high = *mask.iter().max().unwrap();
            eprintln!("{id}: alpha {low}..{high}");
            assert!(high.saturating_sub(low) > 35, "low contrast: {id}");
            assert!(
                renderer.layer_stats().extra_passes >= 1,
                "shader not executed: {id}"
            );
            let mut hash = DefaultHasher::new();
            mask.hash(&mut hash);
            assert!(hashes.insert(hash.finish()), "duplicate: {id}");
            data.extend(mask);
        }
        if let Some(path) = std::env::var_os("BUD_CAPTURE_SHADER_MASKS") {
            std::fs::write(path, data).unwrap();
        }
    }

    #[test]
    fn paper_patterns_are_distinct_and_have_static_fallbacks() {
        let mut hashes = HashSet::new();
        for mode in 0..SHADERS.len() {
            let mask = &static_masks()[mode * MASK_LEN..(mode + 1) * MASK_LEN];
            assert!(*mask.iter().max().unwrap() - *mask.iter().min().unwrap() > 35);
            let mut hasher = DefaultHasher::new();
            mask.hash(&mut hasher);
            assert!(hashes.insert(hasher.finish()));
            assert_eq!(fallback(mode).size(), (WIDTH, HEIGHT));
        }
    }
}
