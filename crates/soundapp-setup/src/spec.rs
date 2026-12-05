//! What the installer needs to know about SoundApp R. Generated from
//! `installer/file-associations.json`; regenerate rather than editing the
//! extension lists by hand.

use nui_shell::setup::spec::{FileType, Predecessor, SetupSpec, UpdateSource};

/// The key the app passes to `single_instance::claim`.
pub const INSTANCE_KEY: &str = "SoundAppR-single-instance-v1";

static FILE_TYPES: [FileType; 7] = [
    FileType {
        group: "mp3",
        description: "MP3 Audio File",
        icon: "mp3.ico",
        extensions: &["mp3"],
    },
    FileType {
        group: "m4a",
        description: "AAC Audio File",
        icon: "m4a.ico",
        extensions: &["m4a", "m4b", "aac", "aa"],
    },
    FileType {
        group: "flac",
        description: "FLAC Audio File",
        icon: "flac.ico",
        extensions: &["flac"],
    },
    FileType {
        group: "ogg",
        description: "Ogg Audio File",
        icon: "ogg.ico",
        extensions: &["ogg", "oga", "opus", "ogm", "mogg"],
    },
    FileType {
        group: "midi",
        description: "MIDI Audio File",
        icon: "midi.ico",
        extensions: &["mid", "midi", "kar", "rmi"],
    },
    FileType {
        group: "mod",
        description: "Tracker Module",
        icon: "mod.ico",
        extensions: &["mptm", "mod", "mo3", "s3m", "xm", "it", "669", "amf", "ams", "c67", "dbm", "digi", "dmf", "dsm", "dsym", "dtm", "far", "fmt", "imf", "ice", "j2b", "m15", "mdl", "med", "mms", "mt2", "mtm", "mus", "nst", "okt", "plm", "psm", "pt36", "ptm", "sfx", "sfx2", "st26", "stk", "stm", "stx", "stp", "symmod", "ult", "wow", "gdm", "oxm", "umx", "xpk", "ppm", "mmcmp"],
    },
    FileType {
        group: "pcm",
        description: "Audio File",
        icon: "pcm.ico",
        extensions: &["mp2", "mpa", "wav", "aif", "aiff", "pcm", "wma", "asf", "ape", "wv", "wvc", "tta", "mka", "amr", "3ga", "ac3", "eac3", "dts", "dtshd", "caf", "au", "snd", "voc", "tak", "mpc", "mp+"],
    },
];

pub static SPEC: SetupSpec = SetupSpec {
    id: "SoundAppR",
    display_name: "SoundApp R",
    description: "Native audio player for FFmpeg formats, tracker modules and MIDI",
    publisher: "David Renelt",
    exe: "soundapp_r.exe",
    instance_key: Some(INSTANCE_KEY),
    launch_after: true,
    update: Some(UpdateSource::Github { repo: "herrbasan/soundApp_R" }),
    file_types: &FILE_TYPES,
    settings_dir: Some("%APPDATA%\\SoundAppR"),
    predecessor: Some(Predecessor {
        uninstall_key: r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{FF8BFF2E-7D33-44E5-BA21-1E2C06AE8C63}_is1",
        silent_args: "/VERYSILENT /NORESTART /SUPPRESSMSGBOXES",
    }),
    icon_png: Some(include_bytes!("../../../Material/soundApp_app_icon.png")),
};
