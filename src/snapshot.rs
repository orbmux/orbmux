use anyhow::Result;
use std::{
    fs::{self, File, OpenOptions},
    io::{BufWriter, ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

pub fn write_snapshot(path: &Path, directory: &File, next: &impl serde::Serialize) -> Result<()> {
    let temp = path.with_extension("json.tmp");
    // The directory lock makes a leftover scratch entry ours to discard. A fresh
    // inode keeps old contents and permissions out of the new snapshot.
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let mut writer = BufWriter::new(&file);
    serde_json::to_writer(&mut writer, next)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    file.sync_all()?;
    fs::rename(&temp, path)?;
    directory.sync_all()?;
    Ok(())
}
