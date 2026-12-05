fn main() {
    println!("cargo:rerun-if-changed=design/dsp.json");
    println!("cargo:rerun-if-changed=design/tokens.json");
    fission_design_system_codegen::generate(fission_design_system_codegen::Config {
        dsp_path: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("design/dsp.json"),
        out_file: "design.rs".into(),
        type_name: "BartenderDesign".into(),
        crate_path: "fission::theme".into(),
    })
    .expect("generate Bartender design system");
}
