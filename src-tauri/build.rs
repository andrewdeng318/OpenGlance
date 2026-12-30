fn main() {
    use std::env;
    use std::path::PathBuf;
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;

        println!("cargo:rerun-if-changed=src/platform/capture.m");
        println!("cargo:rerun-if-changed=src/platform/import.m");
        println!("cargo:rerun-if-changed=src/platform/system_audio.m");
        println!("cargo:rerun-if-changed=src/platform/quit.m");
        println!("cargo:rerun-if-changed=src/platform/interaction.m");
        println!("cargo:rerun-if-changed=src/platform/call_activity.m");
        println!("cargo:rerun-if-changed=src/platform/calendar.m");
        println!("cargo:rerun-if-changed=src/platform/text.m");
        let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
        let mut objects = Vec::new();
        let lib_path = out_dir.join("libog_capture.a");

        for name in ["capture", "system_audio", "quit", "interaction", "import", "call_activity", "calendar", "text"] {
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
    let staged = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("resources/speakers");
    println!("cargo:rerun-if-changed=resources/speakers/OpenGlanceSpeakers");
    println!("cargo:rerun-if-changed=resources/speakers/Sortformer_v2.1.mlmodelc/coremldata.bin");
    let helper = staged.join("OpenGlanceSpeakers");
    let weights = staged.join("Sortformer_v2.1.mlmodelc/coremldata.bin");
    let mut header = [0u8; 16];
    let mach_o = std::fs::File::open(&helper).ok().is_some_and(|mut file| {
        use std::io::Read;
        file.read_exact(&mut header).is_ok()
            && header[..4] == [0xcf, 0xfa, 0xed, 0xfe]
            && u32::from_le_bytes(header[12..16].try_into().unwrap()) == 2
    });
    if mach_o && weights.is_file() {
        println!("cargo:rustc-env=OPENGLANCE_SPEAKERS_DIR={}", staged.display());
    }
    tauri_build::build();
}
