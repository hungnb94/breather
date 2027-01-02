mod bundle;
mod dmg;
mod icon;
mod install;
mod shortcuts;

use std::error::Error;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: cargo xtask <bundle|dmg|install>";

fn main() -> ExitCode {
    match run(std::env::args().nth(1).as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(task: Option<&str>) -> Result<(), Box<dyn Error>> {
    match task {
        Some("bundle") => {
            println!("{}", bundle::release()?.display());
        }
        Some("dmg") => {
            println!("{}", dmg::create(&bundle::universal()?)?.display());
        }
        Some("install") => {
            let installed = install::install(&bundle::release()?, Path::new("/Applications"))?;
            println!("installed {}", installed.display());
            println!("If Breather is running, quit it and open it again.");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
