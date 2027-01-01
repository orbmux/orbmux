//! Scripted public-workflow checks. The local fixture cannot supply consent,
//! an independent author's observations or evidence of a published revision.
use super::{Orb, Repo, lock, lockfile, native, plug, tmux::Tmux};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

const MARKER: &str = "UNSENT_80";
const APPROVALS: &str = "state/orbmux/plug/approvals.json";

fn public(text: &str) {
    let joined = text.replace(['\n', '\r'], "");
    for private in [MARKER, "orbint_", "paired-test-token"] {
        assert!(
            !joined.contains(private),
            "private content in public output"
        );
    }
}

fn binary(orb: &Orb) -> PathBuf {
    orb.dir.join("bin/orbmux")
}

fn fresh() -> Orb {
    let mut orb = Orb::new();
    fs::set_permissions(&orb.dir, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(orb.dir.join("bin")).unwrap();
    super::trial_terminal::install_file(env!("CARGO_BIN_EXE_orbmux"), binary(&orb));
    super::trial_terminal::install_file(env!("CARGO_BIN_EXE_orbmuxd"), orb.dir.join("bin/orbmuxd"));
    assert!(!orb.dir.join("config").exists());
    assert!(!orb.dir.join(APPROVALS).exists());
    // Use the installed guide's disposable orb instead of the harness's seeded one.
    orb.config = plug::config(&orb.dir).join("orb.json");
    setup(&orb, "## Give the profile a test thread", &[], true);
    private_file(&orb.config);
    orb
}

fn command(orb: &Orb, program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.env_clear()
        .env("HOME", &orb.dir)
        .env("XDG_CONFIG_HOME", orb.dir.join("config"))
        .env("XDG_DATA_HOME", orb.dir.join("data"))
        .env("XDG_STATE_HOME", orb.dir.join("state"))
        .env("PATH", orb.dir.join("bin"))
        .current_dir(orb.dir.join("work"));
    cmd
}

fn cli(orb: &Orb, cwd: &Path, args: &[&str]) -> String {
    let output = command(orb, &binary(orb))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    public(&stdout);
    public(&stderr);
    assert!(output.status.success(), "{args:?} {stderr}");
    stdout
}

fn snippet<'a>(guide: &'a str, section: &str) -> &'a str {
    block(guide, section, "lua")
}

fn block<'a>(guide: &'a str, section: &str, language: &str) -> &'a str {
    guide
        .split_once(&format!("{section}\n"))
        .and_then(|(_, body)| body.split("\n## ").next())
        .and_then(|body| body.split_once(&format!("```{language}\n")))
        .and_then(|(_, code)| code.split_once("```"))
        .map(|(code, _)| code)
        .unwrap_or_else(|| panic!("missing {language} example in {section}"))
}

fn private_file(path: &Path) {
    assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

fn setup(orb: &Orb, section: &str, vars: &[(&str, &str)], success: bool) {
    let guide = cli(orb, &orb.dir, &["plug", "guide"]);
    let path = std::env::join_paths(
        std::iter::once(orb.dir.join("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let out = command(orb, Path::new("/bin/sh"))
        .env("PATH", path)
        .envs(vars.iter().copied())
        .args(["-ec", block(&guide, section, "sh")])
        .output()
        .unwrap();
    public(&String::from_utf8_lossy(&out.stdout));
    let err = String::from_utf8_lossy(&out.stderr);
    public(&err);
    assert_eq!(out.status.success(), success, "{section}: {err}");
}

fn start(orb: &mut Orb) {
    orb.start_command(command(orb, &binary(orb)));
}

fn terminal(orb: &Orb, width: &str) -> Tmux {
    let tm = plug::client(orb, &orb.dir);
    // new-session -x sets a session override. Set it before any UI draws.
    tm.run(&["set", "default-size", &format!("{width}x32")]);
    tm
}

fn assert_width(tm: &Tmux, pane: &str, width: &str) {
    assert_eq!(
        tm.run(&["display", "-p", "-t", pane, "#{pane_width}"]),
        width
    );
}

fn project(orb: &Orb, tm: &Tmux, width: &str, guide: &str) -> PathBuf {
    let work = orb.dir.join("work");
    cli(orb, &work, &["plug", "new", "my-board"]);
    let root = work.join("my-board");
    let result = cli(
        orb,
        &root,
        &[
            "plug",
            "test",
            ".",
            "--fixture",
            "fixture.json",
            "--command",
            "MyBoard",
        ],
    );
    assert!(result.contains("Review changes"));
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        root.to_str().unwrap(),
        binary(orb).to_str().unwrap(),
        "plug",
        "playground",
        ".",
        "--fixture",
        "fixture.json",
        "--command",
        "MyBoard",
    ]);
    assert_width(tm, &pane, width);
    tm.shows(&pane, "> Review changes");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Run tests");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "Next thread");
    tm.shows(&pane, "lua/my_board/init.lua:");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Run tests");
    let module = root.join("lua/my_board/init.lua");
    let working = fs::read_to_string(&module).unwrap();
    fs::write(&module, "local =").unwrap();
    tm.shows(&pane, "Reload failed");
    tm.shows(&pane, "> Run tests");
    let repaired = working.replace("MyBoard", "Review queue");
    let probe = snippet(guide, "## Inspect the live heading");
    fs::write(&module, repaired.replacen('\n', &format!("\n{probe}\n"), 1)).unwrap();
    tm.shows(&pane, "Review queue");
    tm.shows(&pane, "> Run tests");
    tm.command(&pane, "Lua my-board");
    tm.shows(&pane, "Lua live · my-board");
    assert!(!tm.capture(&pane).contains("Review queue"));
    tm.command(&pane, "lua =title()");
    tm.shows(&pane, "Review queue");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "> Run tests");
    fs::write(&module, &repaired).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "> Run tests");
    tm.keys(&pane, &["C-c"]);

    let scenario = snippet(guide, "## 3. Replay an agent question");
    fs::write(root.join("question.lua"), scenario).unwrap();
    let report: Value = serde_json::from_str(&cli(
        orb,
        &root,
        &[
            "plug",
            "playground",
            ".",
            "--fixture",
            "fixture.json",
            "--command",
            "MyBoard",
            "--scenario",
            "question.lua",
            "--headless",
        ],
    ))
    .unwrap();
    let steps = report["checkpoints"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0]["pending"], "question");
    assert_eq!(steps[1]["online"], false);
    assert_eq!(steps[2]["online"], true);
    assert_eq!(steps[2]["pending"], "question");
    assert_eq!(steps[2]["at_ms"], 1500);
    assert!(!orb.dir.join(APPROVALS).exists());
    fs::write(
        root.join("plugin/label.lua"),
        snippet(guide, "## Add a shared label"),
    )
    .unwrap();
    root
}

fn fixture(root: &Path) -> (Repo, String) {
    let repo = Repo::new();
    for file in [
        "plugin/my_board.lua",
        "plugin/label.lua",
        "lua/my_board/init.lua",
        "fixture.json",
        "question.lua",
    ] {
        let path = repo.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(root.join(file), &path).unwrap();
    }
    repo.git(&["add", "plugin", "lua", "fixture.json", "question.lua"]);
    // The same guide and source should produce the same fixture pin at both widths.
    let output = repo
        .command()
        .env("GIT_AUTHOR_DATE", "2026-12-24T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-24T00:00:00Z")
        .args(["commit", "-qm", "Add the thread board"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let pin = repo.git(&["rev-parse", "HEAD"]);
    assert_eq!(pin.len(), 40);
    assert!(!repo.git(&["ls-files"]).contains("setup.lua"));
    let head = repo.commit("plugin/my_board.lua", "error('moved branch executed')");
    assert_ne!(head, pin);
    (repo, pin)
}

fn approve(orb: &Orb, tm: &Tmux, width: &str, repo: Option<&Repo>, expected: &str) {
    // Drop inherited environment, including Git configuration, agent sockets
    // and credentials. Only the test upload-pack transport can fetch a pin.
    let mut env = Command::new("env");
    if let Some(repo) = repo {
        repo.env(&mut env);
    }
    let extra: Vec<_> = env
        .get_envs()
        .map(|(k, v)| format!("{}={}", k.to_str().unwrap(), v.unwrap().to_str().unwrap()))
        .collect();
    let review = || {
        let dir = orb.dir.join("work");
        let mut args = vec![
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            "-c",
            dir.to_str().unwrap(),
            "/bin/sh",
            "-c",
            r#"env -i HOME="$HOME" XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_STATE_HOME="$XDG_STATE_HOME" XDG_DATA_HOME="$XDG_DATA_HOME" PATH="$PATH" TERM="$TERM" "$@"; echo exit=$?; exec cat"#,
            "install",
        ];
        args.extend(extra.iter().map(String::as_str));
        let bin = binary(orb);
        args.extend([bin.to_str().unwrap(), "plug", "install"]);
        let pane = tm.run(&args);
        assert_width(tm, &pane, width);
        tm.shows(&pane, "Confirm");
        let output = tm.run(&["capture-pane", "-pJ", "-S", "-", "-t", &pane]);
        public(&output);
        assert!(output.contains(expected), "{output}");
        if repo.is_some() {
            assert!(output.contains("alice/my-board"), "{output}");
        }
        assert!(!orb.dir.join(APPROVALS).exists());
        pane
    };
    if repo.is_some() {
        public(&tm.answer(&review(), "n", false));
        assert!(!lockfile(orb).exists());
        assert!(!orb.dir.join(APPROVALS).exists());
    }
    public(&tm.answer(&review(), "y", true));
    assert!(orb.dir.join(APPROVALS).is_file());
}

fn dashboard(orb: &Orb, tm: &Tmux, width: &str) -> String {
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        orb.dir.join("work").to_str().unwrap(),
        binary(orb).to_str().unwrap(),
        "-c",
        orb.config.to_str().unwrap(),
        "dashboard",
    ]);
    assert_width(tm, &pane, width);
    tm.shows(&pane, "Active sessions");
    tm.command(&pane, "MyBoard");
    tm.shows(&pane, "Review queue");
    tm.shows(&pane, "> default");
    public(&tm.capture(&pane));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Active sessions");
    pane
}

fn open_label(tm: &Tmux, pane: &str, profile: &str) {
    tm.command(pane, &format!("Plug storage my-board label {profile}.json"));
    tm.shows(pane, "Allow shared storage?");
    public(&tm.capture(pane));
    tm.keys(pane, &["y"]);
}

fn storage_profiles(author: &Orb, installer: &Orb, width: &str) -> Orb {
    let mut authority = fresh();
    start(&mut authority);
    let admin = terminal(&authority, width);
    let pane = admin.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        binary(&authority).to_str().unwrap(),
        "dashboard",
    ]);
    assert_width(&admin, &pane, width);
    admin.shows(&pane, "Active sessions");
    admin.keys(&pane, &["C-b", "w"]);
    admin.shows(&pane, "New workspace");
    admin.keys(&pane, &["End", "Enter"]);
    admin.shows(&pane, "Workspace name");
    admin.keys(&pane, &["Board", "Enter"]);
    admin.shows(&pane, "Board · No sessions");
    drop(admin);

    let source = |orb: &Orb| cli(orb, &orb.dir, &["plug", "storage-id", "my-board"]);
    let local_id = source(author);
    let git_id = source(installer);
    assert!(local_id.starts_with("local:"));
    assert!(git_id.starts_with("git:"));
    let ids = [
        ("AUTHOR_ID", local_id.trim()),
        ("INSTALLER_ID", git_id.trim()),
    ];
    let section = "## Grant access to the test workspace";
    setup(&authority, section, &ids, true);
    // Rerunning the example must never rotate a participant's active credentials.
    setup(&authority, section, &ids, false);
    let access = plug::config(&authority.dir).join("board-access");
    for (orb, name, id) in [
        (author, "author", local_id),
        (installer, "installer", git_id),
    ] {
        let dest = plug::config(&orb.dir);
        for ext in ["grant", "json"] {
            let file = format!("{name}.{ext}");
            let src = access.join(&file);
            private_file(&src);
            fs::copy(src, dest.join(&file)).unwrap();
        }
        let caps: Value = serde_json::from_str(&cli(
            orb,
            &dest,
            &["capabilities", "--profile", &format!("{name}.json")],
        ))
        .unwrap();
        let data = &caps["data"];
        assert_eq!(
            data["operations"],
            json!(["capabilities.read", "plugin-data.read", "plugin-data.write"])
        );
        assert_eq!(data["plugin_data"]["scope"], "workspace:Board");
        assert_eq!(data["plugin_data"]["source"], id.trim());
        assert_eq!(data["plugin_data"]["namespace"], "cards");
    }
    authority
}

fn conflict(
    (author, tm, local): (&Orb, &Tmux, &str),
    (installer, other, pinned): (&Orb, &Tmux, &str),
    width: &str,
) {
    let mut authority = storage_profiles(author, installer, width);
    open_label(tm, local, "author");
    tm.shows(local, "missing r0");
    authority.stop();
    tm.shows(local, "offline");
    tm.keys(local, &["r"]);
    tm.shows(local, "Ready r0");
    tm.shows(local, "pending 1");
    tm.keys(local, &["q"]);
    tm.shows(local, "Active sessions");
    start(&mut authority);
    open_label(other, pinned, "installer");
    other.shows(pinned, "missing r0");
    other.keys(pinned, &["w"]);
    other.shows(pinned, "Working r1");
    open_label(tm, local, "author");
    tm.shows(local, "Ready r0");
    tm.shows(local, "conflict");

    let list = || cli(author, &author.dir, &["plug", "storage-queue", "list"]);
    let pending = list();
    for hidden in ["Ready", "Working", "label"] {
        assert!(!pending.contains(hidden));
    }
    let rows: Vec<Value> = serde_json::from_str(&pending).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["blocked"], "conflict");
    let id = rows[0]["id"].as_str().unwrap();
    let review: Value = serde_json::from_str(&cli(
        author,
        &author.dir,
        &["plug", "storage-queue", "review", id, "author.json"],
    ))
    .unwrap();
    assert_eq!(review["base"]["status"], "missing");
    assert_eq!(review["edits"][0]["value"], "Ready");
    assert_eq!(review["remote"]["value"], "Working");
    assert_eq!(review["remote"]["revision"], 1);
    assert_eq!(pending, list());
    other.shows(pinned, "Working r1");
    for (tm, pane) in [(tm, local), (other, pinned)] {
        public(&tm.capture(pane));
        tm.run(&["kill-pane", "-t", pane]);
    }
    for (orb, name) in [(author, "author"), (installer, "installer")] {
        cli(&authority, &authority.dir, &["integration", "revoke", name]);
        let revoked = command(orb, &binary(orb))
            .current_dir(plug::config(&orb.dir))
            .args(["capabilities", "--profile", &format!("{name}.json")])
            .output()
            .unwrap();
        public(&String::from_utf8_lossy(&revoked.stderr));
        assert!(!revoked.status.success());
    }
}

fn return_to_pane(client: &native::Client<'_>, source: &str) {
    client.keys(&["C-a", "a"]);
    client.at(source);
}

fn handoff(orb: &mut Orb, width: &str) {
    let rig = super::trial_terminal::terminal(orb, binary(orb).to_str().unwrap());
    let script = rig.server.run(&["show-options", "-gqv", "@orbmux-script"]);
    assert!(
        Path::new(&script).starts_with(orb.dir.canonicalize().unwrap()),
        "tmux must load the installed plugin"
    );
    let tm = &rig.terminals;
    tm.run(&["set", "default-size", &format!("{width}x34")]);
    let source = rig
        .server
        .run(&["split-window", "-P", "-F", "#{pane_id}", "/bin/sh"]);
    let enter = || {
        let client = rig.attach("plain");
        client.at(&source);
        assert_width(tm, &client.pane, width);
        client.keys(&["C-a", "a"]);
        client.shows("Active sessions");
        tm.command(&client.pane, "MyBoard");
        client.shows("Review queue");
        client.shows("> default");
        public(&tm.capture(&client.pane));
        client.keys(&["Enter"]);
        client.shows("Write a prompt");
        client.keys(&["i"]);
        client
    };
    let first = enter();
    first.text(MARKER);
    first.keys(&["C-g"]);
    first.shows("UNSENT_80 edited");
    first.keys(&["C-g"]);
    first.shows("Editor exited with exit status: 1");
    first.shows("UNSENT_80 edited");
    assert!(!tm.capture(&first.pane).contains("rejected"));
    first.keys(&["Escape"]);
    first.shows("i compose");
    tm.command(&first.pane, "MyBoard");
    first.shows("Review queue");
    public(&tm.capture(&first.pane));
    for (cmd, expected, close) in [
        ("Inspect", "Next thread", "Escape"),
        ("Messages", "Messages ·", "Escape"),
        ("Plug health", "my-board · Git · approved", "q"),
    ] {
        tm.command(&first.pane, cmd);
        first.shows(expected);
        public(&tm.capture(&first.pane));
        first.keys(&[close]);
        first.shows("Review queue");
    }
    public(&orb.run(&["list"]).to_string());
    public(&orb.run(&["status"]).to_string());
    cli(orb, &orb.dir, &["plug", "health"]);
    cli(orb, &orb.dir, &["plug", "storage-queue", "list"]);
    return_to_pane(&first, &source);
    public(&tm.capture(&first.pane));
    tm.run(&["kill-pane", "-t", &first.pane]);
    orb.stop();
    start(orb);
    let second = enter();
    second.shows("UNSENT_80 edited");
    second.keys(&["Escape"]);
    second.shows("i compose");
    tm.command(&second.pane, "DraftDiscard");
    second.shows("Discard draft?");
    second.keys(&["y"]);
    second.shows("Draft discarded");
    tm.command(&second.pane, "Drafts");
    second.shows("No private drafts");
    public(&tm.capture(&second.pane));
    second.keys(&["Escape"]);
    second.shows("i compose");
    return_to_pane(&second, &source);
    tm.run(&["kill-pane", "-t", &second.pane]);
    orb.stop();
    start(orb);
    let final_client = rig.attach("plain");
    final_client.at(&source);
    assert_width(tm, &final_client.pane, width);
    final_client.keys(&["C-a", "a"]);
    final_client.shows("Active sessions");
    tm.command(&final_client.pane, "Drafts");
    final_client.shows("No private drafts");
    public(&tm.capture(&final_client.pane));
    final_client.keys(&["Escape"]);
    final_client.shows("Active sessions");
    return_to_pane(&final_client, &source);
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

fn trial(width: &str) {
    let mut author = fresh();
    let tm = terminal(&author, width);
    let guide = cli(&author, &author.dir.join("work"), &["plug", "guide"]);
    let root = project(&author, &tm, width, &guide);
    let (repo, pin) = fixture(&root);
    fs::copy(
        root.join("setup.lua"),
        plug::config(&author.dir).join("init.lua"),
    )
    .unwrap();
    approve(&author, &tm, width, None, root.to_str().unwrap());
    let approval = fs::read(author.dir.join(APPROVALS)).unwrap();
    start(&mut author);
    let local = dashboard(&author, &tm, width);

    let mut installer = fresh();
    let other = terminal(&installer, width);
    let init = snippet(&guide, "## Share a pinned version")
        .replace("REPLACE_WITH_FULL_40_DIGIT_COMMIT", &pin);
    fs::write(plug::config(&installer.dir).join("init.lua"), init).unwrap();
    approve(&installer, &other, width, Some(&repo), &pin);
    assert_eq!(
        lock(&installer)["plugins"]["my-board"],
        json!({
            "source":"https://github.com/alice/my-board.git", "requested":format!("commit:{pin}"), "commit":pin
        })
    );
    assert_eq!(approval, fs::read(author.dir.join(APPROVALS)).unwrap());
    assert_ne!(approval, fs::read(installer.dir.join(APPROVALS)).unwrap());
    start(&mut installer);
    let pinned = dashboard(&installer, &other, width);
    conflict((&author, &tm, &local), (&installer, &other, &pinned), width);
    handoff(&mut installer, width);
    assert_eq!(lock(&installer)["plugins"]["my-board"]["commit"], pin);
    eprintln!("Verified at {width} columns · local fixture {pin}");
}

#[test]
fn narrow_board() {
    trial("50");
}

#[test]
fn wide_board() {
    trial("120");
}
