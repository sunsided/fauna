//! Generates the ECS world from `ecs.yaml`.

use std::fs::File;
use std::io::BufReader;

use sillyecs_build::EcsCode;

fn main() {
    println!("cargo:rerun-if-changed=ecs.yaml");
    let file = File::open("ecs.yaml").expect("ecs.yaml is next to build.rs");
    EcsCode::generate(BufReader::new(file))
        .expect("ecs.yaml is valid")
        .write_files()
        .expect("OUT_DIR is writable");
}
