use super::*;

#[test]
fn exported_demo_installs_both_profiles_through_local_git_only() {
    for mode in ["board", "full"] {
        let orb = Orb::new();
        let work = orb.dir.join("work");
        let script = plug::shell(&orb)
            .args(["plug", "distribution-example", "demo"])
            .output()
            .unwrap();
        assert!(script.status.success(), "{script:?}");
        fs::write(work.join("demo.sh"), script.stdout).unwrap();
        let tm = plug::client(&orb, &orb.dir);
        let dir = work.to_str().unwrap();
        tm.run(&["set-environment", "-g", "TMPDIR", dir]);
        tm.run(&[
            "set-environment",
            "-g",
            "ORBMUX_BIN",
            env!("CARGO_BIN_EXE_orbmux"),
        ]);
        let pane = tm.run(&[
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            "-c",
            dir,
            &format!("sh demo.sh {mode}; echo exit=$?; exec cat"),
        ]);
        tm.run(&["resize-window", "-t", &pane, "-x", "180", "-y", "52"]);
        if mode == "full" {
            tm.fetch(&pane, "bob/base");
            tm.fetch(&pane, "team/kanban");
        }
        tm.shows(&pane, CONFIRM);
        let report = tm.finish(&pane, "y", true);
        assert!(
            report.contains("Disk  kanban · Configured") && report.contains("opts.title"),
            "{report}"
        );
        let root = fs::read_dir(&work)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.is_dir())
            .unwrap();
        let config = root.join("config/orbmux");
        let lock: Value =
            serde_json::from_slice(&fs::read(config.join("plug-lock.json")).unwrap()).unwrap();
        assert_eq!(lock["plugins"].as_object().unwrap().len(), 2);
        let full = mode == "full";
        assert_eq!(config.join("init.lua").exists(), full);
        assert_eq!(root.join("repos/alice").exists(), full);
        assert_eq!(lock.get("distributions").is_some(), full);
        let requests = fs::read_to_string(root.join("fetches")).unwrap();
        assert_eq!(
            requests,
            if full {
                "alice/setup\nbob/base\nteam/kanban\n"
            } else {
                "bob/base\nteam/kanban\n"
            }
        );
        assert!(!orb.dir.join("config/orbmux").exists());
    }
}
