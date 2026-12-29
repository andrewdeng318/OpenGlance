fn main() {
    #[cfg(target_os = "macos")]
    {
        use std::env;
        use std::path::PathBuf;
        use std::process::Command;

        println!("cargo:rerun-if-changed=src/platform/capture.m");
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let obj_path = out_dir.join("og_capture.o");
        let lib_path = out_dir.join("libog_capture.a");

        let status = Command::new("clang")
            .args([
                "-c",
                "-fobjc-arc",
                "-fmodules",
                "-O2",
                "-mmacosx-version-min=13.0",
                "src/platform/capture.m",
                "-o",
            ])
            .arg(&obj_path)
            .status()
            .expect("failed to invoke clang for src/platform/capture.m");
        assert!(status.success(), "clang failed to compile capture.m");

        let ar_status = Command::new("ar")
            .args(["crus"])
            .arg(&lib_path)
            .arg(&obj_path)
            .status()
            .expect("failed to invoke ar for libog_capture.a");
        assert!(ar_status.success(), "ar failed to archive libog_capture.a");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=og_capture");
        for fw in [
            "ScreenCaptureKit",
            "CoreMedia",
            "CoreVideo",
            "VideoToolbox",
            "ImageIO",
            "UniformTypeIdentifiers",
            "CoreGraphics",
            "Foundation",
            "AppKit",
        ] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
    tauri_build::build();
}
