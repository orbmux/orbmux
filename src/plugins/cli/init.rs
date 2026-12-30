//! Add a starter to a fresh or plugins-only profile without replacing dotfiles.
use anyhow::{Context, Result, ensure};
use std::fs;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

macro_rules! template {
    ($path:literal) => {
        (
            $path,
            include_bytes!(concat!("../../../examples/starter/", $path)).as_slice(),
        )
    };
}

// Publish the root last so the default import remains usable during setup.
const FILES: &[(&str, &[u8])] = &[
    template!("lua/plugins/example.lua"),
    template!("lua/config/options.lua"),
    template!("lua/config/keymaps.lua"),
    template!("lua/config/autocmds.lua"),
    template!("lua/config/lazy.lua"),
    template!("init.lua"),
];

pub(super) fn create(root: &Path) -> Result<()> {
    for dir in [
        root.to_owned(),
        root.join("lua"),
        root.join("lua/config"),
        root.join("lua/plugins"),
    ] {
        ensure!(!dir.is_symlink(), "symlink at {}", dir.display());
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut missing = Vec::new();
    for &(name, contents) in FILES {
        let path = root.join(name);
        match path.symlink_metadata() {
            Ok(meta) => ensure!(meta.is_file(), "expected a regular file at {name}"),
            Err(e) if e.kind() == ErrorKind::NotFound => missing.push((name, contents)),
            Err(e) => return Err(e).with_context(|| format!("checking {name}")),
        }
    }

    println!("Config  {}", root.display());
    let existing_root = root.join("init.lua").try_exists()?;
    let existing_lazy = root.join("lua/config/lazy.lua").try_exists()?;
    for (name, contents) in missing {
        // A custom lazy.lua without a setup call can rely on implicit
        // discovery. Adding an explicit root would disable that fallback.
        if name == "init.lua" && existing_lazy {
            println!("Kept lua/config/lazy.lua as the entry point");
            continue;
        }
        let path = root.join(name);
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        file.write_all(contents)?;
        file.persist_noclobber(&path)
            .with_context(|| format!("creating {name}"))?;
        println!("Created {name}");
    }
    if existing_root {
        println!("Kept init.lua · your root controls plugin setup. See :help config");
    }
    println!("Edit lua/config/ and lua/plugins/ · apply with :Plug reload");
    Ok(())
}
