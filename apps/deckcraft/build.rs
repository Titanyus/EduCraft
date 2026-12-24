//! Windows only: embed the app icon and version info (VERSIONINFO) into `educraft.exe`, so it
//! shows in Explorer, the taskbar, the Start menu and Alt-Tab.
//!
//! On every other target this does nothing. A missing resource compiler is a warning, so a
//! cross-compile from macOS or Linux still links, unless `DECKCRAFT_REQUIRE_WINRES=1` turns it
//! into an error (for release builds).
//!
//! `DECKCRAFT_BUILD_CHANNEL=nightly-v1` selects the Nightly flavor: `cfg(deckcraft_nightly_v1)`,
//! the deeper nightly icon, `ProductName "DeckCraft Nightly"` and the exact prepared
//! `DECKCRAFT_VERSION` as ProductVersion (the Launcher checks ProductVersion, not FileVersion).

#[path = "../../crates/ui-egui/src/app_version.rs"]
mod app_version;
#[path = "src/build_channel.rs"]
mod build_channel;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=DECKCRAFT_BUILD_CHANNEL");
    println!("cargo:rustc-check-cfg=cfg(deckcraft_nightly_v1)");
    let nightly = match std::env::var("DECKCRAFT_BUILD_CHANNEL").as_deref() {
        Ok("nightly-v1") => {
            println!("cargo:rustc-cfg=deckcraft_nightly_v1");
            true
        }
        // An empty value (an unset CI input) means the default stable build.
        Ok("stable" | "") | Err(std::env::VarError::NotPresent) => false,
        _ => {
            eprintln!("unsupported DECKCRAFT_BUILD_CHANNEL (expected stable or nightly-v1)");
            std::process::exit(1);
        }
    };
    println!("cargo:rerun-if-changed=../../assets/app-icon/deckcraft.ico");
    println!("cargo:rerun-if-changed=../../assets/app-icon/deckcraft-nightly.ico");
    println!("cargo:rerun-if-env-changed=DECKCRAFT_REQUIRE_WINRES");
    println!("cargo:rerun-if-env-changed=DECKCRAFT_VERSION");
    let built_version = if nightly {
        match std::env::var("DECKCRAFT_VERSION") {
            Ok(version) if build_channel::is_nightly_version(&version) => version,
            _ => {
                eprintln!("nightly-v1 requires an explicit DECKCRAFT_VERSION feed identity");
                std::process::exit(1);
            }
        }
    } else {
        app_version::EDUCRAFT_VERSION.to_string()
    };
    println!("cargo:rustc-env=DECKCRAFT_BUILT_VERSION={built_version}");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(build_channel::windows_icon_path(nightly))
        .set("ProductName", if nightly { "DeckCraft Nightly" } else { "EduCraft" })
        .set("FileDescription", if nightly { "DeckCraft Nightly presentations" } else { "EduCraft presentations" })
        .set("CompanyName", "EduCraft")
        .set("LegalCopyright", "Copyright (c) the DeckCraft and EduCraft authors. MIT OR Apache-2.0.")
        .set("OriginalFilename", "educraft.exe")
        .set("InternalName", "educraft");
    res.set("ProductVersion", &built_version).set("FileVersion", &built_version);
    // Explorer reads the numbers, not the strings: major.minor.patch.0, 16 bits each.
    let numbers = built_version.split(['.', '-']).take(3).fold(0u64, |v, part| v << 16 | u64::from(part.parse::<u16>().unwrap_or(0))) << 16;
    res.set_version_info(winresource::VersionInfo::FILEVERSION, numbers).set_version_info(winresource::VersionInfo::PRODUCTVERSION, numbers);
    if nightly {
        // The Launcher verifies the PE ProductVersion against the exact feed identity, not FileVersion.
        res.set("ProductVersion", &built_version);
    }
    if let Err(e) = res.compile() {
        if std::env::var_os("DECKCRAFT_REQUIRE_WINRES").is_some() {
            eprintln!("embedding Windows resources failed: {e}");
            std::process::exit(1);
        }
        println!("cargo:warning=educraft.exe built without icon/version resources: {e}");
    }
}
