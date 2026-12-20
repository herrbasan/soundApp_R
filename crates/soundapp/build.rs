// Compiles the C bridge over the reference SoundApp FFmpeg decoder and wires up
// linking against the pinned FFmpeg 8.1 LGPL import libs.
//
// The actual compile+archive runs through `vcvars64.bat` in a generated batch
// file: `cl.exe` needs the MSVC environment (INCLUDE/LIB/PATH), and driving that
// from Rust would mean a nest of quoting. A .bat has no such failure mode.
//
// The FFmpeg runtime DLLs are copied next to every produced binary (the profile
// dir and its `deps/` subdir, where `cargo test` puts test harnesses) so both
// `soundapp_r.exe` and `cargo test` resolve avformat-62.dll etc. at load time.

use std::path::{Path, PathBuf};
use std::process::Command;

const FFMPEG_INC_DEPS: &str =
    r"D:\Work\_GIT\SoundApp\libs\ffmpeg-napi-interface\deps\ffmpeg\include";
const FFMPEG_LIB_DIR: &str = r"D:\Work\_GIT\SoundApp\libs\ffmpeg-napi-interface\deps\win\lib";
const FFMPEG_BIN_DIR: &str = r"D:\Work\_GIT\SoundApp\bin\win_bin";

/// Import libs the bridge links against (order matters: dependents first).
const LINK_LIBS: [&str; 6] = [
    "avformat",
    "avcodec",
    "avutil",
    "swresample",
    "swscale",
    "avfilter",
];

/// Bungee Basic (third-party, MPL-2.0) pinned source checkout, relative to the
/// repository root. The source is NOT vendored in git (`.deps/` is ignored);
/// the build fails with a clear message when the pinned checkout is missing.
const BUNGEE_DEP_REL: &str = ".deps/bungee";
const BUNGEE_PIN_TAG: &str = "v2.4.43";
const BUNGEE_PIN_COMMIT: &str = "f52feafedd8e7423982daba1a9a48f7ddfd76f85";

/// libopenmpt TU groups, one per vendored VS2022 project. Each project's
/// Release|x64 `<PreprocessorDefinitions>` / `<LanguageStandard*>` is read
/// from the .vcxproj itself, so the define sets cannot drift from upstream.
///
/// The per-project split is load-bearing, not cosmetic: libopenmpt's own
/// define set contains `STB_VORBIS_HEADER_ONLY` (its TUs see declarations
/// only), while `ext/stb_vorbis.vcxproj` compiles `stb_vorbis.c` WITHOUT
/// that define — that TU is where the implementation symbols come from.
/// Compiling every TU with the libopenmpt set empties `stb_vorbis.c` and the
/// archive links with unresolved `stb_vorbis_*` symbols the moment any real
/// binary pulls the decoder (the standalone harness in target/openmpt-work
/// worked around exactly this by recompiling stb_vorbis.c separately).
struct OpenmptGroup {
    project: PathBuf,
    sources: Vec<PathBuf>,
    defines: String,
    /// `/std:` flag from the project's `<LanguageStandard>` (C++) or
    /// `<LanguageStandard_C>` (C) — libopenmpt TUs are C++20, ext decoders C17.
    std_flag: &'static str,
}

fn openmpt_groups(root: &Path) -> Vec<OpenmptGroup> {
    let projects = [
        "build/vs2022win10/libopenmpt-small.vcxproj",
        "build/vs2022win10/ext/minimp3.vcxproj",
        "build/vs2022win10/ext/miniz.vcxproj",
        "build/vs2022win10/ext/stb_vorbis.vcxproj",
    ];
    projects
        .iter()
        .map(|rel| {
            let project = root.join(rel);
            let xml = std::fs::read_to_string(&project)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", project.display()));
            let base = project.parent().unwrap();
            let mut sources = Vec::new();
            let mut rest = xml.as_str();
            while let Some(pos) = rest.find("<ClCompile Include=\"") {
                rest = &rest[pos + 20..];
                let end = rest.find('"').expect("unterminated ClCompile Include");
                let path = base.join(rest[..end].replace('\\', "/"));
                if !path.exists() {
                    panic!(
                        "libopenmpt source listed by MSVC project is missing: {}",
                        path.display()
                    );
                }
                println!("cargo:rerun-if-changed={}", path.display());
                sources.push(path);
                rest = &rest[end + 1..];
            }
            assert!(
                !sources.is_empty(),
                "{} lists no ClCompile entries",
                project.display()
            );

            // The single Release|x64 <ItemDefinitionGroup> carries this
            // project's define set and language standard.
            let (defines, std_flag) = release_x64_settings(&xml, &project);
            OpenmptGroup {
                project,
                sources,
                defines,
                std_flag,
            }
        })
        .collect()
}

/// Extract the Release|x64 `PreprocessorDefinitions` (as a ready `/D` string)
/// and the language-standard flag from a vendored .vcxproj.
fn release_x64_settings(xml: &str, project: &Path) -> (String, &'static str) {
    let mut rest = xml;
    while let Some(pos) = rest.find("<ItemDefinitionGroup") {
        let open_end = pos
            + rest[pos..]
                .find('>')
                .expect("unterminated ItemDefinitionGroup");
        let header = &rest[pos..open_end];
        let Some(body_end) = rest[open_end..].find("</ItemDefinitionGroup>") else {
            break;
        };
        let body = &rest[open_end..open_end + body_end];
        if header.contains("'Release|x64'") {
            let element = |name: &str| -> Option<String> {
                let open = format!("<{name}>");
                let start = body.find(&open)? + open.len();
                let end = start + body[start..].find("</")?;
                Some(body[start..end].to_string())
            };
            let mut defines = String::new();
            if let Some(list) = element("PreprocessorDefinitions") {
                for entry in list.split(';') {
                    // `%(...)` inheritance tokens are MSBuild-only.
                    if entry.is_empty() || entry.starts_with("%(") {
                        continue;
                    }
                    defines.push_str(&format!(" /D{entry}"));
                }
            } else {
                panic!(
                    "{} Release|x64 has no PreprocessorDefinitions",
                    project.display()
                );
            }
            let std_flag = match element("LanguageStandard").as_deref() {
                Some("stdcpp20") => "/std:c++20",
                Some(other) => panic!(
                    "unhandled LanguageStandard {other:?} in {}",
                    project.display()
                ),
                None => match element("LanguageStandard_C").as_deref() {
                    Some("stdc17") => "/std:c17",
                    Some(other) => {
                        panic!(
                            "unhandled LanguageStandard_C {other:?} in {}",
                            project.display()
                        )
                    }
                    None => "",
                },
            };
            return (defines, std_flag);
        }
        rest = &rest[open_end + body_end..];
    }
    panic!(
        "{} has no Release|x64 ItemDefinitionGroup",
        project.display()
    );
}

/// FFmpeg runtime DLLs that must sit beside the executable.
const RUNTIME_DLLS: [&str; 7] = [
    "avformat-62.dll",
    "avcodec-62.dll",
    "avutil-60.dll",
    "swresample-6.dll",
    "avfilter-11.dll",
    "avdevice-62.dll",
    "swscale-9.dll",
];

/// FluidSynth runtime DLLs (vendored, dynamically linked — LGPL). Both must
/// sit beside the executable: `libfluidsynth-3.dll` is the synth, `sndfile.dll`
/// is its SF3 loader dependency.
const FLUIDSYNTH_DLLS: [&str; 2] = ["libfluidsynth-3.dll", "sndfile.dll"];

fn env_path(name: &str, fallback: &str) -> PathBuf {
    println!("cargo:rerun-if-env-changed={name}");
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(fallback))
}

fn main() {
    println!("cargo:rerun-if-changed=src/ffmpeg_bridge.cpp");
    println!("cargo:rerun-if-changed=src/bungee_shim.cpp");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=vendor/ffmpeg-decoder/decoder.cpp");
    println!("cargo:rerun-if-changed=vendor/ffmpeg-decoder/decoder.h");

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ffmpeg_include = env_path("SOUNDAPP_FFMPEG_INCLUDE", FFMPEG_INC_DEPS);
    let ffmpeg_lib = env_path("SOUNDAPP_FFMPEG_LIB", FFMPEG_LIB_DIR);
    let ffmpeg_bin = env_path("SOUNDAPP_FFMPEG_BIN", FFMPEG_BIN_DIR);
    let decoder_dir = manifest_dir.join("vendor").join("ffmpeg-decoder");
    let cpp = manifest_dir.join("src").join("ffmpeg_bridge.cpp");
    let obj = out_dir.join("ffmpeg_bridge.obj");
    let lib = out_dir.join("ffmpeg_bridge.lib");
    let app_ico = manifest_dir
        .join("assets")
        .join("icons")
        .join("app.ico");
    println!("cargo:rerun-if-changed={}", app_ico.display());
    let app_rc = out_dir.join("soundapp.rc");
    let app_res = out_dir.join("soundapp.res");
    let icon_rc_path = app_ico.to_string_lossy().replace('\\', "/");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let mut numeric: Vec<u32> = version
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    numeric.resize(4, 0);
    let numeric_version = format!(
        "{},{},{},{}",
        numeric[0], numeric[1], numeric[2], numeric[3]
    );
    std::fs::write(
        &app_rc,
        format!(
            "1 ICON \"{icon_rc_path}\"\n\
             1 VERSIONINFO\n\
             FILEVERSION {numeric_version}\n\
             PRODUCTVERSION {numeric_version}\n\
             FILEFLAGSMASK 0x3fL\n\
             FILEFLAGS 0x0L\n\
             FILEOS 0x40004L\n\
             FILETYPE 0x1L\n\
             FILESUBTYPE 0x0L\n\
             BEGIN\n\
               BLOCK \"StringFileInfo\"\n\
               BEGIN\n\
                 BLOCK \"040904b0\"\n\
                 BEGIN\n\
                   VALUE \"CompanyName\", \"David Renelt\\0\"\n\
                   VALUE \"FileDescription\", \"SoundApp R\\0\"\n\
                   VALUE \"FileVersion\", \"{version}\\0\"\n\
                   VALUE \"InternalName\", \"soundapp_r\\0\"\n\
                   VALUE \"OriginalFilename\", \"soundapp_r.exe\\0\"\n\
                   VALUE \"ProductName\", \"SoundApp R\\0\"\n\
                   VALUE \"ProductVersion\", \"{version}\\0\"\n\
                 END\n\
               END\n\
               BLOCK \"VarFileInfo\"\n\
               BEGIN\n\
                 VALUE \"Translation\", 0x409, 1200\n\
               END\n\
             END\n"
        ),
    )
    .expect("failed to write application resource script");

    let vcvars = find_vcvars().unwrap_or_else(|| {
        panic!(
            "could not locate vcvars64.bat — install Visual Studio 2022 with the \
             \"Desktop development with C++\" workload. Optional dependency overrides: \
             SOUNDAPP_FFMPEG_INCLUDE, SOUNDAPP_FFMPEG_LIB, SOUNDAPP_FFMPEG_BIN"
        )
    });

    // --- Generate + run the compile batch file ---------------------------------
    // The FFmpeg bridge translation unit becomes `ffmpeg_bridge.lib`.
    let bat = out_dir.join("build_ffmpeg_bridge.bat");
    let bat_body = format!(
        "@echo off\r\n\
         call \"{vcvars}\" || exit /b 1\r\n\
         rc.exe /nologo /fo \"{res}\" \"{rc}\" || exit /b 1\r\n\
         cl.exe /nologo /c /O2 /EHsc /std:c++17 /MD \
         /I\"{inc_deps}\" /I\"{inc_src}\" \
         \"{cpp}\" /Fo\"{obj}\" || exit /b 1\r\n\
         lib.exe /nologo /OUT:\"{lib}\" \"{obj}\" || exit /b 1\r\n",
        vcvars = vcvars.display(),
        res = app_res.display(),
        rc = app_rc.display(),
        inc_deps = ffmpeg_include.display(),
        inc_src = decoder_dir.display(),
        cpp = cpp.display(),
        obj = obj.display(),
        lib = lib.display(),
    );
    std::fs::write(&bat, bat_body).expect("failed to write compile batch file");

    let output = Command::new("cmd.exe")
        .args(["/C", &bat.to_string_lossy()])
        .output()
        .expect("failed to spawn cmd.exe for FFmpeg bridge compile");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        panic!(
            "FFmpeg bridge compile failed (exit {:?})\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}",
            output.status.code()
        );
    }
    if !lib.exists() {
        panic!(
            "FFmpeg bridge archive was not produced at {}",
            lib.display()
        );
    }
    if !app_res.exists() {
        panic!("application resource was not produced at {}", app_res.display());
    }
    println!("cargo:rustc-link-arg={}", app_res.display());
    build_openmpt(&manifest_dir, &out_dir, &vcvars);
    build_bungee(&manifest_dir, &out_dir, &vcvars);

    // --- Link instructions ------------------------------------------------------
    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=ffmpeg_bridge");
    println!("cargo:rustc-link-lib=static=openmpt");
    println!("cargo:rustc-link-lib=static=bungee_bridge");
    println!("cargo:rustc-link-search=native={}", ffmpeg_lib.display());
    for lib in LINK_LIBS {
        println!("cargo:rustc-link-lib=dylib={lib}");
    }
    // FluidSynth 2.6.1 (vendored import lib + runtime DLLs).
    let fluidsynth_root = manifest_dir.join("vendor").join("fluidsynth");
    println!(
        "cargo:rustc-link-search=native={}",
        fluidsynth_root.join("lib").display()
    );
    println!("cargo:rustc-link-lib=dylib=libfluidsynth-3");

    // --- Stage the FFmpeg runtime DLLs next to the produced binaries ------------
    // Find the target/<profile> ancestor instead of counting parents: the CI
    // runner's OUT_DIR layout put a fixed up-3 into target/release/build, which
    // silently staged the runtime DLLs where make-dist never looks (v0.2.7).
    let profile = std::env::var("PROFILE").expect("PROFILE not set for build script");
    let profile_dir = out_dir
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == profile))
        .unwrap_or_else(|| panic!("no '{profile}' ancestor in OUT_DIR {}", out_dir.display()))
        .to_path_buf();
    let mut destinations = vec![profile_dir.clone()];
    destinations.push(profile_dir.join("deps"));
    println!(
        "cargo:warning=staging runtime DLLs from {} into {:?} (OUT_DIR = {})",
        ffmpeg_bin.display(),
        destinations,
        out_dir.display()
    );

    let bin_dir = ffmpeg_bin.as_path();
    for dll in RUNTIME_DLLS {
        let src = bin_dir.join(dll);
        if !src.exists() {
            panic!("required FFmpeg runtime DLL missing: {}", src.display());
        }
        for dest_dir in &destinations {
            // Create, don't skip: a missing destination dir must not silently
            // produce a release with no runtime DLLs (CI v0.2.7 failure).
            std::fs::create_dir_all(dest_dir).unwrap_or_else(|e| {
                panic!("failed to create {}: {e}", dest_dir.display())
            });
            let dest = dest_dir.join(dll);
            // Skip the copy when the destination is already byte-identical, so a
            // rebuild does not churn file mtimes (and thus downstream relinks).
            if files_identical(&src, &dest) {
                continue;
            }
            std::fs::copy(&src, &dest).unwrap_or_else(|e| {
                panic!("failed to copy {} → {}: {e}", src.display(), dest.display())
            });
        }
    }

    // --- Stage the vendored FluidSynth DLLs the same way ------------------------
    for dll in FLUIDSYNTH_DLLS {
        let src = fluidsynth_root.join("bin").join(dll);
        if !src.exists() {
            panic!("required FluidSynth runtime DLL missing: {}", src.display());
        }
        for dest_dir in &destinations {
            std::fs::create_dir_all(dest_dir).unwrap_or_else(|e| {
                panic!("failed to create {}: {e}", dest_dir.display())
            });
            let dest = dest_dir.join(dll);
            if files_identical(&src, &dest) {
                continue;
            }
            std::fs::copy(&src, &dest).unwrap_or_else(|e| {
                panic!("failed to copy {} → {}: {e}", src.display(), dest.display())
            });
        }
    }
}

/// Compile the vendored libopenmpt TU groups (see [`OpenmptGroup`]) into one
/// static lib. Sources, defines and language standards all come from the
/// vendored VS2022 projects instead of a second, drifting list here.
fn build_openmpt(manifest_dir: &Path, out_dir: &Path, vcvars: &Path) {
    let root = manifest_dir.join("vendor").join("libopenmpt");
    let groups = openmpt_groups(&root);
    let total: usize = groups.iter().map(|g| g.sources.len()).sum();
    assert!(
        total > 150,
        "unexpectedly small libopenmpt source list ({total})"
    );

    let obj_dir = out_dir.join("openmpt");
    std::fs::create_dir_all(&obj_dir).expect("failed to create openmpt obj dir");
    let lib = out_dir.join("openmpt.lib");
    let bat = out_dir.join("build_openmpt.bat");
    let rsp = out_dir.join("openmpt_lib.rsp");
    let mut body = format!(
        "@echo off\r\ncall \"{}\" || exit /b 1\r\n",
        vcvars.display()
    );
    let mut objects = Vec::new();
    let mut index = 0usize;
    for group in &groups {
        println!("cargo:rerun-if-changed={}", group.project.display());
        for source in &group.sources {
            let obj = obj_dir.join(format!("{index:03}.obj"));
            index += 1;
            body.push_str(&format!(
                "cl.exe /nologo /c /O2 /EHsc /MD {std_flag}{defines} \
                 /I\"{root}\" /I\"{inc}\" /I\"{src}\" /I\"{common}\" \
                 \"{source}\" /Fo\"{obj}\" || exit /b 1\r\n",
                std_flag = group.std_flag,
                defines = group.defines,
                root = root.display(),
                inc = root.join("include").display(),
                src = root.join("src").display(),
                common = root.join("common").display(),
                source = source.display(),
                obj = obj.display(),
            ));
            objects.push(format!("\"{}\"", obj.display()));
        }
    }
    body.push_str(&format!(
        "lib.exe /nologo /OUT:\"{}\" @\"{}\" || exit /b 1\r\n",
        lib.display(),
        rsp.display()
    ));
    std::fs::write(&rsp, objects.join("\r\n")).expect("failed to write openmpt lib response file");
    std::fs::write(&bat, body).expect("failed to write openmpt compile batch file");
    let output = Command::new("cmd.exe")
        .args(["/C", &bat.to_string_lossy()])
        .output()
        .expect("failed to spawn cmd.exe for libopenmpt compile");
    if !output.status.success() {
        panic!(
            "libopenmpt compile failed (exit {:?})\n--- stdout ---\n{}\n--- stderr ---\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    if !lib.exists() {
        panic!("libopenmpt archive was not produced at {}", lib.display());
    }
}

/// Compile the pinned Bungee Basic checkout (third-party, MPL-2.0, `.deps/bungee`)
/// plus our C ABI shim (`src/bungee_shim.cpp`) into `bungee_bridge.lib`.
///
/// Three MSVC translation groups, matching `scripts/quality_lab/bungee/CMakeLists.txt`
/// except for the CRT: the app runs `/MD`, not the lab wrapper's `/MT`.
///   - PFFFT (C): `pffft.c` + `fftpack.c`, `_USE_MATH_DEFINES`, `/fp:fast`.
///   - Bungee (C++20): every `src/*.cpp` verbatim with the upstream defines
///     (`BUNGEE_SELF_TEST=0`, `eigen_assert=BUNGEE_ASSERT1`,
///     `EIGEN_DONT_PARALLELIZE=1`, `BUNGEE_VERSION="v2.4.43-<pin>"`).
///     MSVC has no `-fwrapv`; the fixed-point phase wrap relies on x64
///     two's-complement behaviour (recorded as a limitation in the docs).
///   - Shim (C++20): our `extern "C"` wrapper over `Bungee::Stream<Basic>`.
fn build_bungee(manifest_dir: &Path, out_dir: &Path, vcvars: &Path) {
    let bungee_root = manifest_dir.join("..").join("..").join(BUNGEE_DEP_REL);
    let mut bungee_root = bungee_root
        .canonicalize()
        .unwrap_or_else(|_| bungee_root.clone());
    // cmd.exe/cl.exe reject the `\\?\` verbatim prefix canonicalize adds on Windows.
    if let Some(stripped) = bungee_root.to_string_lossy().strip_prefix(r"\\?\") {
        bungee_root = PathBuf::from(stripped);
    }
    let header = bungee_root.join("bungee").join("Bungee.h");
    let stream_header = bungee_root.join("bungee").join("Stream.h");
    if !header.exists() || !stream_header.exists() {
        panic!(
            "pinned Bungee Basic checkout missing at {} (expected tag {BUNGEE_PIN_TAG}, \
             commit {BUNGEE_PIN_COMMIT}). Clone https://github.com/bungee-audio-stretch/bungee.git \
             into .deps/bungee, check out the pin, and initialise its submodules (eigen, pffft).",
            bungee_root.display()
        );
    }
    let pffft_dir = bungee_root.join("submodules").join("pffft");
    let eigen_dir = bungee_root.join("submodules").join("eigen");
    let pffft_sources = [pffft_dir.join("pffft.c"), pffft_dir.join("fftpack.c")];
    for src in &pffft_sources {
        assert!(
            src.exists(),
            "pinned Bungee submodule file missing: {} (initialise .deps/bungee submodules)",
            src.display()
        );
        println!("cargo:rerun-if-changed={}", src.display());
    }
    assert!(
        eigen_dir.join("Eigen").join("Core").exists(),
        "pinned Bungee eigen submodule missing at {} (initialise .deps/bungee submodules)",
        eigen_dir.display()
    );

    let mut sources: Vec<PathBuf> = std::fs::read_dir(bungee_root.join("src"))
        .unwrap_or_else(|e| panic!("failed to list {}/src: {e}", bungee_root.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension().is_some_and(|e| e == "cpp")).then_some(path)
        })
        .collect();
    sources.sort();
    assert!(
        sources.len() > 10,
        "unexpectedly small Bungee source list ({})",
        sources.len()
    );
    for src in &sources {
        println!("cargo:rerun-if-changed={}", src.display());
    }
    println!("cargo:rerun-if-changed={}", header.display());
    println!("cargo:rerun-if-changed={}", stream_header.display());

    let obj_dir = out_dir.join("bungee");
    std::fs::create_dir_all(&obj_dir).expect("failed to create bungee obj dir");
    let lib = out_dir.join("bungee_bridge.lib");
    let bat = out_dir.join("build_bungee.bat");
    let rsp = out_dir.join("bungee_lib.rsp");
    let shim = manifest_dir.join("src").join("bungee_shim.cpp");
    let version_define = format!("{BUNGEE_PIN_TAG}-{BUNGEE_PIN_COMMIT}");

    let mut body = format!(
        "@echo off\r\ncall \"{}\" || exit /b 1\r\n",
        vcvars.display()
    );
    let mut objects = Vec::new();
    let mut pffft_objects = Vec::new();
    for (i, src) in pffft_sources.iter().enumerate() {
        let obj = obj_dir.join(format!("{i:03}_pffft_{}.obj", i));
        body.push_str(&format!(
            "cl.exe /nologo /c /O2 /MD /D_USE_MATH_DEFINES /fp:fast \
             /I\"{}\" \"{}\" /Fo\"{}\" || exit /b 1\r\n",
            pffft_dir.display(),
            src.display(),
            obj.display()
        ));
        pffft_objects.push(format!("\"{}\"", obj.display()));
    }
    let mut bungee_objects = Vec::new();
    for (i, src) in sources.iter().enumerate() {
        let obj = obj_dir.join(format!("bungee_{i:03}.obj"));
        body.push_str(&format!(
            "cl.exe /nologo /c /O2 /EHsc /std:c++20 /MD \
             /DBUNGEE_SELF_TEST=0 /Deigen_assert=BUNGEE_ASSERT1 /DEIGEN_DONT_PARALLELIZE=1 \
             /DBUNGEE_VERSION=\\\"{version_define}\\\" \
             /I\"{root}\" /I\"{eigen}\" /I\"{pffft}\" \
             \"{src}\" /Fo\"{obj}\" || exit /b 1\r\n",
            root = bungee_root.display(),
            eigen = eigen_dir.display(),
            pffft = pffft_dir.display(),
            src = src.display(),
            obj = obj.display(),
        ));
        bungee_objects.push(format!("\"{}\"", obj.display()));
    }
    let shim_obj = obj_dir.join("bungee_shim.obj");
    body.push_str(&format!(
        "cl.exe /nologo /c /O2 /EHsc /std:c++20 /MD \
         /I\"{root}\" \"{shim}\" /Fo\"{obj}\" || exit /b 1\r\n",
        root = bungee_root.display(),
        shim = shim.display(),
        obj = shim_obj.display(),
    ));
    objects.extend(pffft_objects);
    objects.extend(bungee_objects);
    objects.push(format!("\"{}\"", shim_obj.display()));
    body.push_str(&format!(
        "lib.exe /nologo /OUT:\"{}\" @\"{}\" || exit /b 1\r\n",
        lib.display(),
        rsp.display()
    ));
    std::fs::write(&rsp, objects.join("\r\n")).expect("failed to write bungee lib response file");
    std::fs::write(&bat, body).expect("failed to write bungee compile batch file");
    let output = Command::new("cmd.exe")
        .args(["/C", &bat.to_string_lossy()])
        .output()
        .expect("failed to spawn cmd.exe for Bungee compile");
    if !output.status.success() {
        panic!(
            "Bungee compile failed (exit {:?})\n--- stdout ---\n{}\n--- stderr ---\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    if !lib.exists() {
        panic!(
            "Bungee static archive was not produced at {}",
            lib.display()
        );
    }
}

/// Locate the MSVC VS2022 environment. Prefers `vswhere` (the supported way),
/// then falls back to the three well-known install roots.
fn find_vcvars() -> Option<PathBuf> {
    let vswhere = r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe";
    if Path::new(vswhere).exists() {
        let out = Command::new(vswhere)
            .args([
                "-latest",
                "-products",
                "*",
                "-requires",
                "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
                "-property",
                "installationPath",
            ])
            .output()
            .ok()?;
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !path.is_empty() {
            let bat = PathBuf::from(path).join("VC/Auxiliary/Build/vcvars64.bat");
            if bat.exists() {
                return Some(bat);
            }
        }
    }
    for edition in ["Community", "Professional", "Enterprise", "BuildTools"] {
        let bat = PathBuf::from(format!(
            r"C:\Program Files\Microsoft Visual Studio\2022\{edition}\VC\Auxiliary\Build\vcvars64.bat"
        ));
        if bat.exists() {
            return Some(bat);
        }
    }
    None
}

fn files_identical(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(ma), Ok(mb)) => {
            ma.len() == mb.len() && {
                match (std::fs::read(a), std::fs::read(b)) {
                    (Ok(ca), Ok(cb)) => ca == cb,
                    _ => false,
                }
            }
        }
        _ => false,
    }
}
