use std::{env, fs};
fn main() {
    let file = env::args().nth(1).unwrap();
    let source = fs::read_to_string(file).unwrap();
    let mut front = naga::front::glsl::Frontend::default();
    let module = front.parse(&naga::front::glsl::Options::from(naga::ShaderStage::Fragment), &source).unwrap_or_else(|err| panic!("{}",err.emit_to_string(&source)));
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap();
    print!("{}", naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::EXPLICIT_TYPES).unwrap());
}
