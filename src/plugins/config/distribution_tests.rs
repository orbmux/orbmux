use super::*;

fn profile(path: &Path) -> Roots {
    Roots {
        config: path.to_owned(),
        data: path.join("data"),
        state: path.join("state"),
    }
}

#[test]
fn invalid_distributions_never_become_skippable_plugin_diagnostics() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let roots = profile(dir.path());
    for spec in [
        "distribution='team/start',tag='v2',branch='main'",
        "distribution='team/start',commit='short'",
        "distribution='team/start',pin=true",
        "distribution='team/start',dir='mine'",
        "distribution='team/start',import='plugins'",
        "distribution='team/start','other/name'",
        "distribution='https://private@example.org/start.git'",
    ] {
        fs::write(
            roots.config.join("init.lua"),
            format!("require('plug').setup({{{{{spec}}}}})"),
        )?;
        let err = format!("{:#}", read(&roots).unwrap_err());
        assert!(
            err.contains("init.lua") && !err.contains("private@"),
            "{err}"
        );
    }
    Ok(())
}

#[test]
fn personal_distributions_are_ordered_and_separate_from_plugins() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let roots = profile(dir.path());
    fs::create_dir_all(dir.path().join("lua/plugins"))?;
    let path = dir.path().join("lua/plugins/custom.lua");
    fs::write(
        &path,
        "return {{distribution='b/base',branch='main'},'team/tool'}",
    )?;
    fs::write(
        dir.path().join("init.lua"),
        r#"
        require("plug").setup({
            {distribution="a/starter",tag="stable"},
            {import="plugins"},
            {distribution="c/starter",commit=string.rep("a",40)},
            {distribution="a/starter"},
        })
    "#,
    )?;
    let mine = personal(&roots)?;
    assert!(mine.layers.is_empty() && mine.resolved_lock.is_none() && mine.diagnostics.is_empty());
    assert_eq!(mine.specs.len(), 1);
    assert_eq!(mine.specs[0].name(), "tool");
    let list = &mine.distributions;
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].source, "https://github.com/a/starter.git");
    assert_eq!(list[0].requested, "tag:stable");
    assert_eq!(list[1].source, "https://github.com/b/base.git");
    assert_eq!(list[1].origin, path);
    assert_eq!(list[1].requested, "branch:main");
    assert_eq!(list[2].requested, format!("commit:{}", "a".repeat(40)));
    assert_eq!(list[3].requested, "HEAD");
    Ok(())
}

fn parse(files: &[(&str, &str)]) -> Result<Declarations> {
    let snapshot = files
        .iter()
        .map(|(name, body)| (PathBuf::from(name), body.as_bytes().to_owned()))
        .collect();
    downloaded("https://github.com/a/starter.git", &snapshot)
}

#[test]
fn snapshot_imports_are_read_from_verified_bytes_in_a_fresh_interpreter() -> Result<()> {
    let files = [
        (
            "lua/plugins/z.lua",
            "assert(seen and not orb and not io and not os and not debug) return {'a/end'}",
        ),
        (
            "lua/plugins/init.lua",
            "assert(not seen) seen=true return {{distribution='b/base'}, 'a/start'}",
        ),
        ("lua/plugins/a.lua", "return {{import='more.tools'}}"),
        ("lua/more/tools/item.lua", "return {'a/item'}"),
        ("lua/ignored.lua", "error('not an import')"),
    ];
    let implicit = parse(&files)?;
    let mut explicit = files.to_vec();
    explicit.push(("init.lua", "require('plug').setup('plugins')"));
    let explicit = parse(&explicit)?;
    assert_eq!(implicit.distributions, explicit.distributions);
    assert_eq!(implicit.specs, explicit.specs);
    assert_eq!(
        implicit.specs.iter().map(Spec::name).collect::<Vec<_>>(),
        ["start", "item", "end"]
    );
    assert_eq!(
        implicit.distributions[0].origin,
        implicit.root.join("lua/plugins/init.lua")
    );
    Ok(())
}

#[test]
fn downloaded_declarations_block_unsupported_code_before_following_children() {
    for (body, expected) in [
        ("return {{dir='~/mine',dev=true}}", "dir"),
        ("return {{'a/tool',dependencies={{dir='any'}}}}", "dir"),
        ("return {{'a/tool',dev=true}}", "dev"),
        (
            "return {{'a/tool',dependencies={{distribution='b/base'}}}}",
            "top-level",
        ),
        ("return {{import='../mine'}}", "invalid import"),
        ("return {{import='elsewhere'}}", "elsewhere"),
        ("return {{import='plugins'}}", "cycle"),
        ("require('plug').dashboard(false) return {}", "interface"),
        ("require('plug').style({}) return {}", "interface"),
        ("require('mine') return {}", "bad profile"),
        ("error('PRIVATE_TEXT')", "bad profile"),
        ("while true do end", "bad profile"),
    ] {
        let error = format!(
            "{:#}",
            parse(&[("lua/plugins/board.lua", body)]).unwrap_err()
        );
        assert!(
            error.contains("lua/plugins/board.lua")
                && error.contains(expected)
                && !error.contains("PRIVATE_TEXT"),
            "{body}: {error}"
        );
    }
    let script = format!(
        "{:#}",
        parse(&[
            ("init.lua", "error('never run')"),
            ("plugin/start.lua", "error('PRIVATE_TEXT')")
        ])
        .unwrap_err()
    );
    assert!(
        script.contains("plugin/start.lua") && !script.contains("PRIVATE_TEXT"),
        "{script}"
    );
    assert!(parse(&[("lua/plugins/../../other.lua", "return {}")]).is_err());
    assert!(parse(&[("README.md", "nothing to configure")]).is_err());
}

#[test]
fn nested_plugin_and_repeated_import_expansion_stays_bounded() {
    let nested = r#"
        local libs = {}
        for i = 1, 512 do libs[i] = "team/lib" end
        require("plug").setup({{"team/owner",dependencies=libs}})
    "#;
    let repeated = r#"
        local imports = {}
        for i = 1, 1024 do imports[i] = {import="plugins"} end
        require("plug").setup(imports)
    "#;
    for (body, limit) in [
        (repeated, "too many distribution imports"),
        (nested, "too many nested plugin declarations"),
    ] {
        let result = parse(&[("init.lua", body), ("lua/plugins/single.lua", "return {}")]);
        assert!(result.is_err(), "expected {limit}");
        let error = format!("{:#}", result.unwrap_err());
        assert!(error.contains(limit), "{error}");
    }
}

#[test]
fn snapshot_directory_with_a_placeholder_is_an_empty_import() -> Result<()> {
    let root = parse(&[
        (
            "init.lua",
            "require('plug').setup({{distribution='team/start'},{import='plugins'}})",
        ),
        ("lua/plugins/.gitkeep", ""),
    ])?;
    assert_eq!(root.distributions.len(), 1);
    assert!(root.specs.is_empty());
    Ok(())
}
