use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::install::copy_tree;
use crate::shortcuts::Shortcuts;
use crate::{icon, shortcuts};

pub const BUNDLE_NAME: &str = "Breather.app";
const EXECUTABLE: &str = "Breather";
const BUNDLE_ID: &str = "io.github.hungnb94.breather";
const URL_SCHEME: &str = "breather";
pub const MINIMUM_MACOS: &str = "26.0";

/// A processor the app can be built for.
#[derive(Clone, Copy)]
pub enum Arch {
    AppleSilicon,
    Intel,
}

impl Arch {
    const ALL: [Self; 2] = [Self::AppleSilicon, Self::Intel];
    const HOST: Self = if cfg!(target_arch = "aarch64") {
        Self::AppleSilicon
    } else {
        Self::Intel
    };

    fn rust_target(self) -> &'static str {
        match self {
            Self::AppleSilicon => "aarch64-apple-darwin",
            Self::Intel => "x86_64-apple-darwin",
        }
    }

    /// As Swift and `lipo` call it.
    pub fn apple_name(self) -> &'static str {
        match self {
            Self::AppleSilicon => "arm64",
            Self::Intel => "x86_64",
        }
    }
}

/// Builds the release binary for this Mac and wraps it into `Breather.app` next
/// to it.
pub fn release() -> Result<PathBuf, Box<dyn Error>> {
    let (root, target) = folders()?;
    let shortcuts = shortcuts::build(
        &root.join("shortcuts"),
        &target.join("shortcuts"),
        &[Arch::HOST],
    )?;
    if shortcuts.is_none() {
        println!("No Shortcuts actions and no Focus filter in this build: they need Xcode.");
    }
    run(&mut cargo_build(&root, &target, shortcuts.as_ref()))?;
    let release = target.join("release");
    let metadata = shortcuts.as_ref().map(|built| built.metadata.as_path());
    bundle(&release.join("breather"), metadata, &release)
}

/// Builds `Breather.app` for every Mac, in a folder of its own. It is the one
/// that users download, so it is an error when a part of it cannot be built.
pub fn universal() -> Result<PathBuf, Box<dyn Error>> {
    let (root, target) = folders()?;
    let output = target.join("universal");
    fs::create_dir_all(&output)?;
    let shortcuts = shortcuts::build(
        &root.join("shortcuts"),
        &output.join("shortcuts"),
        &Arch::ALL,
    )?
    .ok_or("the app for every Mac needs Xcode, for its Shortcuts actions")?;
    let mut build = cargo_build(&root, &target, Some(&shortcuts));
    for arch in Arch::ALL {
        build.args(["--target", arch.rust_target()]);
    }
    run(&mut build)?;
    let binaries = Arch::ALL.map(|arch| target.join(arch.rust_target()).join("release/breather"));
    let binary = output.join("breather");
    join_archs(&binaries, &binary)?;
    bundle(&binary, Some(&shortcuts.metadata), &output)
}

/// The root of the repository and the folder that Cargo builds into.
fn folders() -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .ok_or("xtask has no parent directory")?;
    let target =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    Ok((root.to_owned(), std::path::absolute(target)?))
}

fn cargo_build(root: &Path, target: &Path, shortcuts: Option<&Shortcuts>) -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut build = Command::new(cargo);
    build
        .current_dir(root)
        .env("MACOSX_DEPLOYMENT_TARGET", MINIMUM_MACOS)
        .args([
            "build",
            "--release",
            "--package",
            "breather-app",
            "--target-dir",
        ])
        .arg(target);
    if let Some(shortcuts) = shortcuts {
        build
            .args(["--features", "shortcuts"])
            .env("BREATHER_SHORTCUTS_LIBRARY", &shortcuts.library)
            .env("BREATHER_SWIFT_FOLDERS", &shortcuts.swift_folders);
    }
    build
}

/// Makes one file for several processors out of a file for each.
pub fn join_archs(files: &[PathBuf], output: &Path) -> Result<(), Box<dyn Error>> {
    run(Command::new("lipo")
        .arg("-create")
        .args(files)
        .arg("-output")
        .arg(output))
}

/// `metadata` tells macOS which actions the binary has.
pub fn bundle(
    binary: &Path,
    metadata: Option<&Path>,
    directory: &Path,
) -> Result<PathBuf, Box<dyn Error>> {
    let app = directory.join(BUNDLE_NAME);
    if app.exists() {
        fs::remove_dir_all(&app)?;
    }
    let contents = app.join("Contents");
    let executables = contents.join("MacOS");
    fs::create_dir_all(&executables)?;
    fs::copy(binary, executables.join(EXECUTABLE))?;
    fs::write(contents.join("Info.plist"), info_plist())?;
    let resources = contents.join("Resources");
    write_resources(&resources, metadata)?;
    icon::write(&resources, directory)?;
    run(Command::new("codesign")
        .args([OsStr::new("--force"), OsStr::new("--sign"), OsStr::new("-")])
        .arg(&app))?;
    Ok(app)
}

/// The texts in every language, and what macOS reads of the actions.
fn write_resources(resources: &Path, metadata: Option<&Path>) -> Result<(), Box<dyn Error>> {
    for reasons in &REASONS {
        let folder = resources.join(format!("{}.lproj", reasons.language));
        fs::create_dir_all(&folder)?;
        fs::write(folder.join("InfoPlist.strings"), info_strings(reasons))?;
    }
    if let Some(metadata) = metadata {
        copy_tree(metadata, &resources.join(shortcuts::METADATA))?;
        for (language, strings) in shortcuts::texts::tables() {
            let folder = resources.join(format!("{language}.lproj"));
            fs::write(folder.join("Localizable.strings"), strings)?;
        }
    }
    Ok(())
}

/// Why each permission is asked for, as macOS shows it to the user.
struct Reasons {
    language: &'static str,
    calendar: &'static str,
    apple_events: &'static str,
}

/// The first is the one of the development region.
const REASONS: [Reasons; 3] = [
    Reasons {
        language: "en",
        calendar: "Breather reads your calendar events to time breaks around them. Nothing is changed or stored.",
        apple_events: "Breather runs the scripts you add to a break, which may control other apps.",
    },
    Reasons {
        language: "vi",
        calendar: "Breather đọc sự kiện trong lịch để sắp xếp giờ nghỉ theo đó. Không thay đổi hay lưu lại gì.",
        apple_events: "Breather chạy các script bạn thêm vào giờ nghỉ, và script có thể điều khiển ứng dụng khác.",
    },
    Reasons {
        language: "zh-Hans",
        calendar: "Breather 读取日历事件，以便据此安排休息。不会更改或保存任何内容。",
        apple_events: "Breather 会运行你添加到休息中的脚本，这些脚本可能会控制其他 App。",
    },
];

fn info_strings(reasons: &Reasons) -> String {
    format!(
        "\"NSAppleEventsUsageDescription\" = \"{}\";\n\
         \"NSCalendarsFullAccessUsageDescription\" = \"{}\";\n",
        reasons.apple_events, reasons.calendar
    )
}

fn info_plist() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let icon = icon::NAME;
    let Reasons {
        calendar: calendar_reason,
        apple_events: apple_events_reason,
        ..
    } = REASONS[0];
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>{EXECUTABLE}</string>
    <key>CFBundleIconFile</key>
    <string>{icon}</string>
    <key>CFBundleIdentifier</key>
    <string>{BUNDLE_ID}</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string>
        <string>vi</string>
        <string>zh-Hans</string>
    </array>
    <key>CFBundleName</key>
    <string>Breather</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleURLTypes</key>
    <array>
        <dict>
            <key>CFBundleURLName</key>
            <string>{BUNDLE_ID}</string>
            <key>CFBundleURLSchemes</key>
            <array>
                <string>{URL_SCHEME}</string>
            </array>
        </dict>
    </array>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>LSMinimumSystemVersion</key>
    <string>{MINIMUM_MACOS}</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSAppleEventsUsageDescription</key>
    <string>{apple_events_reason}</string>
    <key>NSCalendarsFullAccessUsageDescription</key>
    <string>{calendar_reason}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
"#
    )
}

pub fn run(command: &mut Command) -> Result<(), Box<dyn Error>> {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed: {status}").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_claims_its_url_scheme() {
        let claimed = "<key>CFBundleURLSchemes</key>\n            <array>\n                <string>breather</string>";

        assert!(info_plist().contains(claimed));
    }

    #[test]
    fn the_app_says_why_its_scripts_control_other_apps() {
        assert!(info_plist().contains("<key>NSAppleEventsUsageDescription</key>"));
    }

    #[test]
    fn the_app_asks_for_nothing_a_web_theme_could_use() {
        let plist = info_plist();

        for key in [
            "NSCameraUsageDescription",
            "NSMicrophoneUsageDescription",
            "NSLocation",
            "NSAppTransportSecurity",
        ] {
            assert!(!plist.contains(key), "{key}");
            for reasons in &REASONS {
                assert!(!info_strings(reasons).contains(key), "{key}");
            }
        }
    }

    #[test]
    fn every_language_says_why_scripts_control_other_apps() {
        for reasons in &REASONS {
            assert!(info_strings(reasons).contains("\"NSAppleEventsUsageDescription\""));
        }
    }

    #[test]
    fn the_app_says_why_it_reads_calendars_in_every_language() {
        let dir = tempfile::tempdir().unwrap();

        let app = bundle(&std::env::current_exe().unwrap(), None, dir.path()).unwrap();

        assert!(info_plist().contains("<key>NSCalendarsFullAccessUsageDescription</key>"));
        for language in ["en", "vi", "zh-Hans"] {
            let strings = app.join(format!(
                "Contents/Resources/{language}.lproj/InfoPlist.strings"
            ));
            let written = fs::read_to_string(&strings).unwrap();
            assert!(written.contains("NSCalendarsFullAccessUsageDescription"));
            run(Command::new("plutil").args(["-lint", "-s"]).arg(strings)).unwrap();
        }
    }

    #[test]
    fn the_bundle_is_complete_and_its_signature_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let binary = std::env::current_exe().unwrap();

        let metadata = dir.path().join("metadata");
        fs::create_dir(&metadata).unwrap();
        fs::write(metadata.join("extract.actionsdata"), "{}").unwrap();

        let app = bundle(&binary, Some(&metadata), dir.path()).unwrap();
        // A second run replaces the first one.
        bundle(&binary, Some(&metadata), dir.path()).unwrap();

        assert!(app.join("Contents/MacOS/Breather").is_file());
        assert!(app.join("Contents/Resources/AppIcon.icns").is_file());
        assert!(info_plist().contains("<key>CFBundleIconFile</key>\n    <string>AppIcon</string>"));
        assert!(!dir.path().join("AppIcon.iconset").exists());
        assert!(
            app.join("Contents/Resources/Metadata.appintents/extract.actionsdata")
                .is_file()
        );
        for reasons in &REASONS {
            let strings = format!("Resources/{}.lproj/Localizable.strings", reasons.language);
            assert!(app.join("Contents").join(strings).is_file());
        }
        run(Command::new("codesign")
            .args(["--verify", "--strict"])
            .arg(&app))
        .unwrap();
        run(Command::new("plutil")
            .args(["-lint", "-s"])
            .arg(app.join("Contents/Info.plist")))
        .unwrap();
    }
}
