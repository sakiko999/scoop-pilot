fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // Keep the portable executable independent of the VC++ redistributable.
        // The Universal CRT is still supplied and updated by Windows.
        static_vcruntime::metabuild();
        println!("cargo:rerun-if-changed=pilot.rc");
        // gpui_platform links the process manifest (including PerMonitorV2).
        // A second resource with ID 1 would prevent MSVC from linking.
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
