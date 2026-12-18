use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let source_dir = manifest.join("../../native/cubiomes");
    let sources = [
        "biomenoise.c",
        "biomes.c",
        "finders.c",
        "generator.c",
        "layers.c",
        "noise.c",
        "quadbase.c",
        "sin.c",
        "terrainnoise.c",
        "util.c",
        "xrms.c",
        "features/abandoned_camp.c",
        "features/end_city.c",
        "features/fortress.c",
        "features/mineshaft.c",
        "features/ocean_ruin.c",
        "features/overworld_fossil.c",
        "features/stronghold.c",
        "mcseedr_shim.c",
    ];
    let mut build = cc::Build::new();
    for source in sources {
        build.file(source_dir.join(source));
    }
    build
        .include(&source_dir)
        .flag_if_supported("-std=c99")
        .flag_if_supported("-fwrapv")
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-sign-compare")
        .flag_if_supported("-Wno-unused-variable")
        .opt_level(2);
    build.compile("mcseedr_cubiomes");
    if cfg!(not(target_os = "windows")) {
        println!("cargo:rustc-link-lib=m");
    }
    println!("cargo:rerun-if-changed={}", source_dir.display());
}
