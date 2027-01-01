use std::{path::Path, process::Command};

#[cfg(feature = "terminal")]
#[path = "build/parallax.rs"]
mod parallax;

fn revision() -> Option<String> {
    // A source archive may be unpacked inside an unrelated repository.
    if !Path::new(".git").exists() {
        return None;
    }
    let output = Command::new("git")
        .args([
            "rev-parse",
            "--git-path",
            "HEAD",
            "--git-common-dir",
            "HEAD",
            "--symbolic-full-name",
            "HEAD",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let info = String::from_utf8(output.stdout).ok()?;
    let mut lines = info.lines();
    let head = lines.next()?;
    let common = Path::new(lines.next()?);
    let hash = lines.next()?.get(..8)?;
    // A checkout changes HEAD, but a commit advances the branch it names.
    println!("cargo:rerun-if-changed={head}");
    if let Some(branch) = lines.next().filter(|name| name.starts_with("refs/")) {
        println!("cargo:rerun-if-changed={}", common.join(branch).display());
    }
    Some(hash.to_owned())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "terminal")]
    {
        println!("cargo:rerun-if-changed=build/parallax.rs");
        println!("cargo:rerun-if-changed=assets/logo.svg");
        parallax::generate();
    }
    let version = env!("CARGO_PKG_VERSION");
    let suffix = revision().map_or_else(String::new, |hash| format!(" ({hash})"));
    println!("cargo:rustc-env=ORBMUX_VERSION={version}{suffix}");
}
