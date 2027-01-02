//! Compiles the Swift code with the actions for Shortcuts and the Focus
//! filter. The arguments of `appintentsmetadataprocessor` belong to Xcode and
//! can change with it.

pub mod texts;

use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::bundle::{Arch, MINIMUM_MACOS, join_archs, run};

/// The name macOS looks for in the resources of an app.
pub const METADATA: &str = "Metadata.appintents";
const MODULE: &str = "BreatherIntents";

/// The protocols whose constant values the metadata is made of.
const PROTOCOLS: &str = r#"["AppIntent", "EntityQuery", "AppEntity", "TransientEntity", "AppEnum", "AppShortcutProviding", "AppShortcutsProvider", "AnyResolverProviding", "AppIntentsPackage", "DynamicOptionsProvider", "SetFocusFilterIntent"]"#;

pub struct Shortcuts {
    pub library: PathBuf,
    pub metadata: PathBuf,
    /// Where the linker finds the Swift runtime, as in `PATH`.
    pub swift_folders: OsString,
}

struct Tools {
    swiftc: PathBuf,
    processor: PathBuf,
    toolchain: PathBuf,
    sdk: PathBuf,
    xcode_build: String,
}

impl Tools {
    /// `None` without a full Xcode: its command line tools have a Swift
    /// compiler but not the processor.
    fn find() -> Option<Self> {
        let processor = PathBuf::from(xcrun(&["--find", "appintentsmetadataprocessor"])?);
        Some(Self {
            swiftc: PathBuf::from(xcrun(&["--find", "swiftc"])?),
            toolchain: processor.ancestors().nth(3)?.to_owned(),
            processor,
            sdk: PathBuf::from(xcrun(&["--sdk", "macosx", "--show-sdk-path"])?),
            xcode_build: build_version(&xcrun(&["xcodebuild", "-version"])?)?.to_owned(),
        })
    }
}

fn xcrun(args: &[&str]) -> Option<String> {
    let output = Command::new("xcrun").args(args).output().ok()?;
    let printed = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| printed.trim().to_owned())
}

fn build_version(printed: &str) -> Option<&str> {
    printed
        .lines()
        .find_map(|line| line.strip_prefix("Build version "))
}

/// Compiles the Swift files of `sources` into `output`, as one library for all
/// of `archs`. `None` when the tools are missing; code that does not compile is
/// an error.
pub fn build(
    sources: &Path,
    output: &Path,
    archs: &[Arch],
) -> Result<Option<Shortcuts>, Box<dyn Error>> {
    let Some(tools) = Tools::find() else {
        return Ok(None);
    };
    if output.exists() {
        fs::remove_dir_all(output)?;
    }
    fs::create_dir_all(output)?;
    let files = swift_files(sources)?;
    let protocols = output.join("protocols.json");
    fs::write(&protocols, PROTOCOLS)?;
    let mut libraries = Vec::new();
    for &arch in archs {
        let folder = output.join(arch.apple_name());
        fs::create_dir(&folder)?;
        let library = folder.join(format!("lib{MODULE}.a"));
        run(Command::new(&tools.swiftc)
            .args(["-emit-library", "-static", "-parse-as-library"])
            .args(["-O", "-whole-module-optimization"])
            .args(["-swift-version", "6", "-module-name", MODULE])
            .args(["-target", &target_triple(arch)])
            .arg("-sdk")
            .arg(&tools.sdk)
            .arg("-import-objc-header")
            .arg(sources.join("breather.h"))
            .arg("-emit-const-values-path")
            .arg(const_values(&folder))
            .args(["-Xfrontend", "-const-gather-protocols-file", "-Xfrontend"])
            .arg(&protocols)
            .arg("-o")
            .arg(&library)
            .args(&files))?;
        libraries.push(library);
    }
    let library = output.join(format!("lib{MODULE}.a"));
    join_archs(&libraries, &library)?;

    // The actions are the same for every processor, so one describes them all.
    let described = *archs.first().ok_or("no processor to build for")?;
    let values = const_values(&output.join(described.apple_name()));
    let file_list = output.join("files.txt");
    fs::write(&file_list, lines(&files))?;
    let value_list = output.join("values.txt");
    fs::write(&value_list, lines(&[values]))?;
    run(Command::new(&tools.processor)
        .arg("--output")
        .arg(output)
        .arg("--toolchain-dir")
        .arg(&tools.toolchain)
        .arg("--sdk-root")
        .arg(&tools.sdk)
        .args(["--module-name", MODULE])
        .args(["--xcode-version", &tools.xcode_build])
        .args(["--platform-family", "macOS"])
        .args(["--deployment-target", MINIMUM_MACOS])
        .args(["--target-triple", &target_triple(described)])
        .arg("--source-file-list")
        .arg(&file_list)
        .arg("--swift-const-vals-list")
        .arg(&value_list))?;
    let metadata = output.join(METADATA);
    if !metadata.is_dir() {
        return Err(format!("no {METADATA} came out of {}", tools.processor.display()).into());
    }
    Ok(Some(Shortcuts {
        library,
        metadata,
        swift_folders: std::env::join_paths([
            tools.sdk.join("usr/lib/swift"),
            tools.toolchain.join("usr/lib/swift/macosx"),
        ])?,
    }))
}

fn swift_files(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "swift")
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn const_values(folder: &Path) -> PathBuf {
    folder.join("values.swiftconstvalues")
}

fn target_triple(arch: Arch) -> String {
    format!("{}-apple-macos{MINIMUM_MACOS}", arch.apple_name())
}

fn lines(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| format!("{}\n", path.display()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_that_is_not_there_is_not_an_error() {
        assert_eq!(xcrun(&["--find", "breather-no-such-tool"]), None);
    }

    #[test]
    fn the_build_of_xcode_is_read_from_its_version() {
        let printed = "Xcode 27.2\nBuild version 27B52\n";

        assert_eq!(build_version(printed), Some("27B52"));
        assert_eq!(build_version("Xcode 27.2"), None);
    }

    #[test]
    fn only_the_swift_files_are_compiled_in_a_fixed_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["b.swift", "breather.h", "a.swift"] {
            fs::write(dir.path().join(name), "").unwrap();
        }

        let files = swift_files(dir.path()).unwrap();

        assert_eq!(
            files,
            [dir.path().join("a.swift"), dir.path().join("b.swift")]
        );
    }
}
