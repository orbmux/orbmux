//! A private tmux client with a remapped prefix and a two-outcome editor.
use super::{common::Orb, native::Rig};
use std::{fs, path::Path, process::Command};

// A concurrent fork in the test process can inherit fs::copy's write handle
// and briefly block exec with ETXTBSY. Keep that handle in a separate process.
pub fn install_file(source: impl AsRef<Path>, dest: impl AsRef<Path>) {
    let status = Command::new("cp")
        .arg(source.as_ref())
        .arg(dest.as_ref())
        .status()
        .unwrap();
    assert!(
        status.success(),
        "failed to install {}",
        source.as_ref().display()
    );
}

pub fn terminal(orb: &Orb, bin: &str) -> Rig {
    let rig = Rig::start(orb);
    rig.server.run(&["set", "-g", "@orbmux-bin", bin]);
    for (name, dir) in [
        ("HOME", ""),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
    ] {
        rig.terminals.run(&[
            "set-environment",
            "-g",
            name,
            orb.dir.join(dir).to_str().unwrap(),
        ]);
    }
    let editor = orb.dir.join("editor.py");
    fs::write(
        &editor,
        r#"import sys
from pathlib import Path
path = Path(sys.argv[1])
draft = path.read_text().rstrip("\n")
fail = draft.endswith(" edited")
path.write_text(draft + (" rejected" if fail else " edited") + "\n")
sys.exit(1 if fail else 0)
"#,
    )
    .unwrap();
    for variable in ["EDITOR", "VISUAL"] {
        rig.terminals.run(&[
            "set-environment",
            "-g",
            variable,
            &format!("python3 '{}'", editor.display()),
        ]);
    }
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    // Load only the files a participant receives with the standalone binary.
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::create_dir(orb.dir.join("tmux")).unwrap();
    for file in ["orbmux.tmux", "tmux/orbmux.tmux", "tmux/console.bash"] {
        install_file(checkout.join(file), orb.dir.join(file));
    }
    let entry = orb.dir.join("orbmux.tmux");
    rig.server.run(&[
        "run-shell",
        &shlex::try_quote(entry.to_str().unwrap()).unwrap(),
    ]);
    rig
}
