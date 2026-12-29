fn main() {
    #[cfg(target_os = "macos")]
    {
        use std::env;
        use std::path::PathBuf;
        use std::process::Command;

        println!("cargo:rerun-if-changed=src/platform/capture.m");
        println!("cargo:rerun-if-changed=src/platform/import.m");
        println!("cargo:rerun-if-changed=src/platform/system_audio.m");
        println!("cargo:rerun-if-changed=src/platform/quit.m");
        println!("cargo:rerun-if-changed=src/platform/interaction.m");
        println!("cargo:rerun-if-changed=src/platform/call_activity.m");
        println!("cargo:rerun-if-changed=src/platform/calendar.m");
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let mut objects = Vec::new();
        let lib_path = out_dir.join("libog_capture.a");

        for name in ["capture", "system_audio", "quit", "interaction", "import", "call_activity", "calendar"] {
            let obj_path = out_dir.join(format!("og_{name}.o"));
            let status = Command::new("clang")
                .args([
                    "-c",
                    "-fobjc-arc",
                    "-fmodules",
                    "-O2",
                    "-mmacosx-version-min=13.0",
                    &format!("src/platform/{name}.m"),
                    "-o",
                ])
                .arg(&obj_path)
                .status()
                .expect("failed to invoke clang for macOS capture");
            assert!(status.success(), "clang failed to compile {name}.m");
            objects.push(obj_path);
        }

        let ar_status = Command::new("ar")
            .args(["crus"])
            .arg(&lib_path)
            .args(&objects)
            .status()
            .expect("failed to invoke ar for libog_capture.a");
        assert!(ar_status.success(), "ar failed to archive libog_capture.a");

        println!("cargo:rustc-link-search=native={}", out_dir.display());
        println!("cargo:rustc-link-lib=static=og_capture");
        for fw in [
            "AudioToolbox",
            "CoreAudio",
            "EventKit",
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
