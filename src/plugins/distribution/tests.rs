use super::*;
use std::fs;

#[test]
fn startup_requires_a_verified_distribution_and_a_recovery_path() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let roots = Roots {
        config: dir.path().to_owned(),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').setup({{distribution='alice/orbmux'}})",
    )?;
    let error = super::super::config::read(&roots).unwrap_err();
    let report = format!("{error:#}");
    assert!(
        report.contains("alice/orbmux") && report.contains(":Plug install"),
        "{report}"
    );
    Ok(())
}

#[test]
fn bootstrap_refuses_existing_files_links_and_new_personal_declarations() -> Result<()> {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir()?;
    let roots = Roots {
        config: temp.path().join("config"),
        data: temp.path().join("data"),
        state: temp.path().join("state"),
    };
    let bootstrap = Bootstrap::new("alice/orbmux")?;
    bootstrap.check(&roots)?;
    fs::create_dir_all(roots.config.join("lua/plugins"))?;
    bootstrap.check(&roots)?;
    let init = roots.config.join("init.lua");
    symlink("dangling", &init)?;
    let error = bootstrap.check(&roots).unwrap_err();
    assert!(format!("{error:#}").contains("distribution = \"alice/orbmux\""));
    fs::remove_file(&init)?;
    fs::create_dir(roots.config.join("lua/config"))?;
    let options = roots.config.join("lua/config/options.lua");
    fs::write(&options, "require('plug').reader(false)")?;
    assert!(bootstrap.check(&roots).is_err());
    fs::remove_file(options)?;
    bootstrap.check(&roots)?;
    fs::write(roots.config.join("lua/plugins/mine.lua"), "return {}")?;
    assert!(bootstrap.check(&roots).is_err());
    Ok(())
}

// These walks use the same isolated Lua reader as installation. Only the
// transport and on-disk cache are replaced with already discovered roots.
fn fixture(entries: &[(&str, &str)], personal: &str) -> Result<(Discovery, Declarations)> {
    let parse = |name: &str, list: &str| {
        config::downloaded(
            name,
            &BTreeMap::from([(
                PathBuf::from("init.lua"),
                format!("require('plug').setup({{{list}}})").into_bytes(),
            )]),
        )
    };
    let mut discovery = Discovery::default();
    for (name, list) in entries {
        let source = config::git_source(name)?;
        discovery.snapshots.insert(
            source.clone(),
            Snapshot {
                entry: Entry {
                    source: source.clone(),
                    requested: "HEAD".into(),
                    commit: "a".repeat(40),
                },
                hash: String::new(),
                tree: PathBuf::new(),
                staging: None,
                input: parse(&source, list)?,
                published: Lock::default(),
            },
        );
    }
    Ok((discovery, parse("me", personal)?))
}

fn expand(mut discovery: Discovery, mut input: Declarations) -> Result<Declarations> {
    let roots = Roots {
        config: PathBuf::new(),
        data: PathBuf::new(),
        state: PathBuf::new(),
    };
    discovery.expand(&roots, &Lock::default(), &mut input)?;
    Ok(input)
}

#[test]
fn shared_roots_are_visited_once_in_dependency_order_and_personal_lua_wins() -> Result<()> {
    let entries = [
        ("team/base", "{'team/board',opts={base=true,title='base'}}"),
        (
            "alice/setup",
            "{distribution='team/base'}, {'team/board',opts={title='alice'}}",
        ),
        (
            "bob/setup",
            "{distribution='team/base'}, {'team/board',opts={title='bob',color='red'}}",
        ),
    ];
    let (discovery, personal) = fixture(
        &entries,
        "{'team/board',opts={color='blue'}}, {distribution='alice/setup'},{distribution='bob/setup'}",
    )?;
    let input = expand(discovery, personal)?;
    assert_eq!(
        input
            .layers
            .iter()
            .map(|l| l.root.clone())
            .collect::<Vec<_>>(),
        entries
            .iter()
            .map(|(repo, _)| PathBuf::from(config::git_source(repo).unwrap()))
            .collect::<Vec<_>>()
    );
    let graph = crate::plugins::graph::resolve(&input);
    assert_eq!(graph.nodes.len(), 1);
    assert_eq!(
        graph.nodes[0].opts,
        Some(serde_json::json!({"base":true,"title":"bob","color":"blue"}))
    );
    Ok(())
}

#[test]
fn distribution_paths_have_bounded_depth_work_and_consistent_revisions() -> Result<()> {
    let sources: Vec<_> = (0..=MAX_DEPTH)
        .map(|i| {
            (
                format!("app/d{i}"),
                format!("{{distribution='app/d{}'}}", i + 1),
            )
        })
        .collect();
    let entries: Vec<_> = sources
        .iter()
        .map(|(source, list)| (source.as_str(), list.as_str()))
        .collect();
    let (walk, personal) = fixture(&entries, "{distribution='app/d0'}")?;
    let report = format!("{:#}", expand(walk, personal).unwrap_err());
    assert!(
        report.contains("limit") && report.contains("app/d0") && report.contains("init.lua"),
        "{report}"
    );
    let (walk, personal) = fixture(
        &[("team/base", "")],
        &"{distribution='team/base'},".repeat(MAX_VISITS + 1),
    )?;
    assert!(
        expand(walk, personal)
            .unwrap_err()
            .to_string()
            .contains("limit")
    );
    let (walk, personal) = fixture(
        &[("team/base", "")],
        "{distribution='team/base'}, {distribution='team/base',tag='v2'}",
    )?;
    assert!(
        expand(walk, personal)
            .unwrap_err()
            .to_string()
            .contains("conflicting distribution revisions")
    );
    Ok(())
}

#[test]
fn a_publishers_resolution_is_limited_to_its_own_import_paths() -> Result<()> {
    for (base, selected) in [("other/board", "team/board"), ("team/board", "team/board")] {
        let child = format!("{{'{base}',tag='old',cmd='Legacy',dependencies={{'team/legacy'}}}}");
        let parent =
            format!("{{distribution='team/base'}}, {{'{selected}',resolve=true,tag='stable'}}");
        let entries = [
            ("team/base", child.as_str()),
            ("alice/setup", parent.as_str()),
        ];
        let (walk, personal) = fixture(&entries, "{distribution='alice/setup'}")?;
        let graph = crate::plugins::graph::resolve(&expand(walk, personal)?);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        let board = graph.get("board").unwrap();
        assert_eq!(board.requested, "tag:stable");
        assert_eq!(board.cmd.is_empty(), base != selected);
        assert_eq!(graph.get("legacy").is_some(), base == selected);
        for list in [
            "{distribution='alice/setup'}, {distribution='team/base'}",
            "{distribution='team/base'}, {distribution='alice/setup'}",
        ] {
            let (walk, personal) = fixture(&entries, list)?;
            let graph = crate::plugins::graph::resolve(&expand(walk, personal)?);
            assert!(graph.selection_error().unwrap().contains("resolve"));
        }
    }
    Ok(())
}

#[test]
fn the_outer_tag_can_select_a_release_for_an_unversioned_child() -> Result<()> {
    let (mut walk, personal) = fixture(
        &[
            ("team/base", "'team/board'"),
            (
                "alice/setup",
                "{distribution='team/base'}, {'team/board',tag='v2'}",
            ),
        ],
        "{distribution='alice/setup'}",
    )?;
    for (publisher, requested, commit) in
        [("team/base", "HEAD", "a"), ("alice/setup", "tag:v2", "b")]
    {
        walk.snapshots
            .get_mut(&config::git_source(publisher)?)
            .unwrap()
            .published
            .plugins
            .insert(
                "board".into(),
                Entry {
                    source: config::git_source("team/board")?,
                    requested: requested.into(),
                    commit: commit.repeat(40),
                },
            );
    }
    let graph = crate::plugins::graph::resolve(&expand(walk, personal)?);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
    assert_eq!(graph.recommendations["board"].commit, "b".repeat(40));
    Ok(())
}
