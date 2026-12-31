fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=pilot.rc");
        println!("cargo:rerun-if-changed=pilot.manifest");
        println!("cargo:rerun-if-changed=../../resources/pilot.ico");
        let version = [
            concat!("PILOT_MAJOR=", env!("CARGO_PKG_VERSION_MAJOR")),
            concat!("PILOT_MINOR=", env!("CARGO_PKG_VERSION_MINOR")),
            concat!("PILOT_PATCH=", env!("CARGO_PKG_VERSION_PATCH")),
        ];
        embed_resource::compile("pilot.rc", version)
            .manifest_required()
            .expect("embed Scoop Pilot resources");
    }
}
