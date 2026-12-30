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
fn downloaded_interface_choices_include_bundled_and_disabled_roles() -> Result<()> {
    let input = parse(&[(
        "init.lua",
        r#"
        local p=require('plug')
        p.dashboard("bundled")
        p.reader(false)
        p.composer({plugin="custom",view="input"})
    "#,
    )])?;
    assert_eq!(
        input.dashboard,
        Some(ProviderChoice::Plugin(Dashboard {
            plugin: "bundled/dashboard".into(),
            view: "dashboard".into(),
        }))
    );
    assert_eq!(input.reader, Some(ProviderChoice::Disabled));
    assert_eq!(
        input.composer,
        Some(ProviderChoice::Plugin(Dashboard {
            plugin: "custom".into(),
            view: "input".into(),
        }))
    );
    Ok(())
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
        ("require('plug').dashboard(true) return {}", "bad profile"),
        ("require('plug').style(1) return {}", "bad profile"),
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
    let scripts = parse(&[("plugin/start.lua", "error('must not run')")]).unwrap();
    assert_eq!(scripts.specs[0].name(), "start.lua");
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

fn composed(first: &str, second: &str, personal_lua: &str) -> Result<Declarations> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("init.lua"),
        format!(
            "local p=require('plug') p.setup({{{{distribution='a/first'}},{{distribution='b/second'}}}}) {personal_lua}"
        ),
    )?;
    let mut input = personal(&profile(dir.path()))?;
    for (declaration, body) in input.distributions.iter().zip([first, second]) {
        let bytes = format!("local p=require('plug') {body}").into_bytes();
        let files = BTreeMap::from([(PathBuf::from("init.lua"), bytes)]);
        input.layers.push(downloaded(&declaration.source, &files)?);
    }
    compose_interfaces(&mut input)?;
    Ok(input)
}

#[test]
fn the_latest_home_wins_independently_of_roles_tabs_and_placements() -> Result<()> {
    let first = r#"
        p.dashboard({plugin='main',view='summary'})
        p.reader({plugin='read',view='preview'})
        p.composer({plugin='send',view='compose'})
        p.tabs({name='code',keys={['<prefix>X']='close'}})
        p.place({read='popup',send='split',main='current'})
    "#;
    let second = r#"
        p.layout({name='board',plugin='main',view='list'})
        p.place({main='vsplit'})
    "#;
    let mine = r#"
        p.reader('bundled')
        p.place({read='current'})
    "#;
    let input = composed(first, second, mine)?;
    assert_eq!(input.layout.unwrap().focus, "board");
    assert!(input.dashboard.is_none());
    assert!(
        matches!(input.reader, Some(ProviderChoice::Plugin(c)) if c.plugin == "bundled/reader")
    );
    assert!(matches!(input.composer, Some(ProviderChoice::Plugin(c)) if c.plugin == "send"));
    assert_eq!(input.tabs.name, "code");
    assert_eq!(input.tabs.keys.len(), 1);
    assert_eq!(input.placements["main"], Placement::Vsplit);
    assert_eq!(input.placements["read"], Placement::Current);
    assert_eq!(input.placements["send"], Placement::Split);
    let input = composed(
        first,
        second,
        "p.tabs({}) p.dashboard(false) p.composer('bundled')",
    )?;
    assert_eq!(input.tabs, TabConfig::default());
    assert!(input.layout.is_none());
    assert_eq!(input.dashboard, Some(ProviderChoice::Disabled));
    assert!(
        matches!(input.composer, Some(ProviderChoice::Plugin(c)) if c.plugin == "bundled/composer")
    );
    Ok(())
}

#[test]
fn style_fields_survive_inherited_and_later_layouts() -> Result<()> {
    let first = r#"
        p.style({
            windows={board={
                highlights={Title='bold',Normal='reverse'},
                keys={z='x',j='k'},statusline={'Title'}
            }},
            reader={highlights={Title='bold',Accent='reverse'}}
        })
    "#;
    let second = r#"
        p.layout({name='board',plugin='main',view='list'})
        p.style({windows={board={keys={z=false}}},reader={highlights={Accent='bold'}}})
    "#;
    let mine = r#"
        p.style({
            windows={board={highlights={Title='reverse'},statusline=false,keys={n='j'}}},
            composer={statusline={'Ready'}}
        })
    "#;
    let input = composed(first, second, mine)?;
    let board = &input.styles.windows["board"];
    assert_eq!(
        board.keys,
        BTreeMap::from([('j', Some('k')), ('z', None), ('n', Some('j'))])
    );
    assert_eq!(board.statusline, Some(vec![]));
    assert_eq!(board.highlights["Title"], board.highlights["Normal"]);
    assert_eq!(
        input.styles.reader.highlights["Title"],
        input.styles.reader.highlights["Accent"]
    );
    assert_eq!(
        input.styles.composer.statusline,
        Some(vec![Segment::Text("Ready".into())])
    );
    Ok(())
}

#[test]
fn only_effective_policies_and_final_windows_are_checked() -> Result<()> {
    let first = r#"
        p.layout({name='old',plugin='first',view='home'})
        p.attach({script='first.lua',layouts={desk={name='side',plugin='first',view='home'}}})
        p.connect({script='first.lua',reader='old'})
    "#;
    let second = r#"
        p.layout({name='new',plugin='other',view='other'})
        p.connect({script='second.lua'})
    "#;
    let input = composed(first, second, "p.style({windows={['desk/side']={}}})")?;
    assert_eq!(
        input.attachment_source.as_deref(),
        Some("https://github.com/a/first.git")
    );
    assert_eq!(
        input.connections_source.as_deref(),
        Some("https://github.com/b/second.git")
    );
    assert!(input.connections.unwrap().reader.is_none());
    let mine = "p.connect({script='own.lua',reader='new'}) p.attach({script='own.lua'})";
    let input = composed(first, second, mine)?;
    assert!(input.attachment_source.is_none() && input.connections_source.is_none());
    assert!(input.attachment.unwrap().layouts.is_empty());
    assert_eq!(input.connections.unwrap().reader.as_deref(), Some("new"));
    Ok(())
}

#[test]
fn dangling_references_report_both_the_rule_and_replacing_layout() {
    for (first, second, expected) in [
        (
            "p.connect({script='links.lua',reader='missing'})",
            "p.layout({name='new',plugin='p',view='v'})",
            "plug.connect",
        ),
        (
            "p.connect({script='links.lua',allow={missing={'new'}}})",
            "p.layout({name='new',plugin='p',view='v'})",
            "plug.connect",
        ),
        (
            "p.style({windows={missing={}}})",
            "p.dashboard(false)",
            "plug.style",
        ),
        (
            "p.style({windows={['desk/missing']={}}})",
            "p.attach({script='policy.lua'})",
            "plug.style",
        ),
    ] {
        let error = format!("{:#}", composed(first, second, "").unwrap_err());
        for marker in [
            "a/first.git/init.lua",
            "b/second.git/init.lua",
            "missing",
            expected,
        ] {
            assert!(error.contains(marker), "{error}");
        }
    }
}

#[test]
fn style_origins_include_the_declaring_import() -> Result<()> {
    let mut input = Declarations::default();
    input.layers.push(parse(&[(
        "lua/plugins/theme.lua",
        "require('plug').style({windows={gone={}}}) return {}",
    )])?);
    let error = format!("{:#}", compose_interfaces(&mut input).unwrap_err());
    assert!(
        error.contains("lua/plugins/theme.lua") && error.contains("gone"),
        "{error}"
    );
    Ok(())
}

#[test]
fn explicit_bundled_choices_do_not_accept_arbitrary_owner_names() {
    for role in ["dashboard", "reader", "composer", "layout"] {
        let body = format!("require('plug').{role}('other')");
        assert!(parse(&[("init.lua", &body)]).is_err());
    }
    assert!(parse(&[("init.lua", "require('plug').layout('bundled')")]).is_err());
}

#[test]
fn a_personal_connection_can_target_the_earlier_layout_without_replacing_it() -> Result<()> {
    let first = "p.layout({columns={{name='from',plugin='one',view='x'}, {name='to',plugin='two',view='y'}}})";
    let second = "p.connect({script='old.lua',allow={to={'from'}}})";
    let mine = "p.connect({script='mine.lua',allow={from={'to'}},reader='to'})";
    let input = composed(first, second, mine)?;
    let policy = input.connections.unwrap();
    assert_eq!(policy.reader.as_deref(), Some("to"));
    assert_eq!(policy.allow, BTreeSet::from([("from".into(), "to".into())]));
    assert_eq!(input.connections_source, None);
    Ok(())
}

#[test]
fn combined_key_maps_still_obey_the_host_key_limit() {
    let first = r#"
        local keys = {}
        for i=1,64 do keys[string.char(196+math.floor(i/64),128+i%64)]='j' end
        p.style({dashboard={keys=keys}})
    "#;
    let result = composed(first, "", "p.style({dashboard={keys={n='j'}}})");
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("too many local keys"), "{error}");
}

#[test]
fn config_modules_in_distributions_use_only_explicit_verified_sources() -> Result<()> {
    let root = ("init.lua", "require('config.lazy')");
    let setup = (
        "lua/config/lazy.lua",
        "require('plug').setup({'team/tool'})",
    );
    let input = parse(&[
        root,
        setup,
        ("lua/config/options.lua", "error('personal discovery only')"),
        (
            "lua/config/keymaps.lua",
            "error('not a distribution script')",
        ),
        (
            "lua/config/autocmds.lua",
            "error('not a distribution script')",
        ),
    ])?;
    assert_eq!(input.specs.len(), 1);
    assert_eq!(input.specs[0].origin, input.root.join(setup.0));
    assert!(parse(&[root]).is_err());
    Ok(())
}
