# Paper Shaders port

Source: https://github.com/paper-design/shaders/tree/6a745ab08e96aadab785e52923bab84d41a5f9fe/packages/shaders/src/shaders (Apache-2.0; see LICENSE and NOTICE). Original eight fragment programs translated with Naga 29.0.4. Bud uses a monochrome alpha palette, virtual layout size, a slowed clock, and a deterministic procedural sampler in place of the browser's noise texture. This leaves the original shape and compositing algorithms intact. No browser or external renderer is needed.

From the repo root, regenerate with:
```sh
git clone https://github.com/paper-design/shaders /tmp/paper-shaders
git -C /tmp/paper-shaders checkout 6a745ab08e96aadab785e52923bab84d41a5f9fe
cargo build --locked --manifest-path scripts/paper-shaders/Cargo.toml
python3 scripts/paper-shaders/generate.py /tmp/paper-shaders/packages/shaders/src /tmp/paper-port scripts/paper-shaders/target/debug/bud-shader-translator
cp /tmp/paper-port/*.wgsl desktop-rune/assets/paper-shaders/
rm desktop-rune/assets/paper-shaders/*.raw.wgsl
BUD_CAPTURE_SHADER_MASKS=/tmp/paper-masks.raw cargo test --manifest-path desktop-rune/Cargo.toml -- --ignored backdrop::tests::gpu_capture_paper_masks
python3 -c 'import zlib,pathlib; pathlib.Path("desktop-rune/assets/paper-shaders/masks.zlib").write_bytes(zlib.compress(pathlib.Path("/tmp/paper-masks.raw").read_bytes(),9))'
```

The static alpha masks are captured from the native GPU at time zero (white ink on black, sRGB blending), in preset order. Used on Reduce Motion and CPU renderers.
