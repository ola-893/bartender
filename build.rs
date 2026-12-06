use fission_design_system_codegen::{generate, Config};
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=design/dsp.json");
    println!("cargo:rerun-if-changed=design/tokens.json");
    let design = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("design/dsp.json");
    generate(
        Config::new(design)
            .out_file("design.rs")
            .type_name("BartenderDesign")
            .crate_path("fission::theme"),
    )
    .expect("generate Bartender design system");
}
