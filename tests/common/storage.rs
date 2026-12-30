//! Private, loopback-only grants for a reviewed storage view.
use super::{common::Orb, plug};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

pub fn source_id(orb: &Orb, name: &str) -> String {
    let output = plug::shell(orb)
        .args(["plug", "storage-id", name])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

pub fn grant_profile(
    orb: &Orb,
    dir: &Path,
    source: &str,
    name: &str,
    write: bool,
    scope: &str,
    share: bool,
) {
    let mut args = vec![
        "integration",
        "grant",
        name,
        "--scope",
        scope,
        "--preset",
        "custom",
        "--allow",
        "plugin-data.read",
        "--source",
        source,
        "--namespace",
        "cards",
    ];
    if write {
        args.extend(["--allow", "plugin-data.write"]);
    }
    if share {
        args.push("--share");
    }
    let grant = orb.run(&args);
    let config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    let file = dir.join(format!("{name}.grant"));
    fs::write(&file, grant.to_string()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let profile = json!({
        "host":"devbox",
        "id":grant["plugin_data"]["daemon_id"],
        "address":config["listen"],
        "grant_file":file.file_name().unwrap().to_str().unwrap(),
    });
    fs::write(dir.join(format!("{name}.json")), profile.to_string()).unwrap();
}
