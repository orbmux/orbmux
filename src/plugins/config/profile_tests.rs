use super::*;
use std::os::unix::fs::symlink;

fn profile() -> Result<(tempfile::TempDir, Roots)> {
    let dir = tempfile::tempdir()?;
    let roots = Roots {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    fs::create_dir_all(roots.config.join("lua/config"))?;
    Ok((dir, roots))
}

#[test]
fn modular_profile_loads_options_before_setup_and_tracks_module_origins() -> Result<()> {
    let (_home, roots) = profile()?;
    let modules = roots.config.join("lua/config");
    fs::create_dir_all(modules.join("ui"))?;
    let helper = modules.join("ui/theme.lua");
    fs::write(
        &helper,
        "assert(not seen and not os and not orb) seen = true return 'cyan'",
    )?;
    fs::write(
        modules.join("options.lua"),
        r#"
        assert(not started)
        local color = require("config.ui.theme")
        require("plug").style({ dashboard = { highlights = { Title = "fg=" .. color } } })
        return { color = color }
    "#,
    )?;
    fs::write(
        modules.join("lazy.lua"),
        r#"
        assert(require("config.options").color == "cyan" and not started)
        started = true
        require("plug").setup({ "alice/tool", { import = "plugins" } })
    "#,
    )?;
    fs::write(modules.join("unused.lua"), "error('not a startup file')")?;
    fs::create_dir_all(roots.config.join("lua/plugins"))?;
    fs::write(
        roots.config.join("lua/plugins/board.lua"),
        "assert(started and require('config.ui.theme') == 'cyan') return {'alice/board'}",
    )?;
    let automatic = read(&roots)?;
    assert_eq!(automatic.specs[0].origin, modules.join("lazy.lua"));
    assert_eq!(
        automatic.interface_files["style"],
        modules.join("options.lua")
    );
    assert!(automatic.styles.dashboard.highlights.contains_key("Title"));
    assert_eq!(automatic.specs[1].name(), "board");
    let init = roots.config.join("init.lua");
    fs::write(
        &init,
        "require('config.lazy') require('config.lazy') require('plug').reader(false)",
    )?;
    let explicit = read(&roots)?;
    assert_eq!(explicit.specs, automatic.specs);
    assert_eq!(explicit.interface_files["reader"], init);
    assert_eq!(explicit.reader, Some(ProviderChoice::Disabled));
    fs::write(
        &helper,
        format!("{}\n-- changed", fs::read_to_string(&helper)?),
    )?;
    assert_ne!(
        explicit,
        read(&roots)?,
        "review must notice edits to a required helper"
    );
    fs::write(&init, "")?;
    assert!(
        read(&roots)?.specs.is_empty(),
        "explicit init retains control"
    );
    Ok(())
}

#[test]
fn options_alone_and_existing_portable_plugins_need_no_root() -> Result<()> {
    let (_home, roots) = profile()?;
    let options = roots.config.join("lua/config/options.lua");
    fs::write(&options, "require('plug').composer(false)")?;
    assert_eq!(read(&roots)?.composer, Some(ProviderChoice::Disabled));
    fs::create_dir_all(roots.config.join("lua/plugins"))?;
    fs::write(
        roots.config.join("lua/plugins/mine.lua"),
        "return {'alice/mine'}",
    )?;
    let before = read(&roots)?;
    assert_eq!(before.specs[0].name(), "mine");
    fs::write(
        roots.config.join("lua/config/autocmds.lua"),
        "error('only at runtime')",
    )?;
    let after = read(&roots)?;
    assert_ne!(before, after);
    assert_eq!(after.specs[1].name(), "config.autocmds");
    assert!(!roots.config.join("init.lua").exists());
    Ok(())
}

#[test]
fn profile_modules_stay_confined_bounded_and_report_the_failing_file() -> Result<()> {
    let (home, roots) = profile()?;
    let modules = roots.config.join("lua/config");
    fs::write(roots.config.join("init.lua"), "require('config.mine')")?;
    let file = modules.join("mine.lua");
    for body in [
        "error('SECRET')",
        "require('config.mine')",
        "require('config...outside')",
        "require('os')",
        "require('config.keymaps')",
        "while true do end",
        "\x1bLua",
        "require('plug').style({ dashboard = { keys = { q = 'n' } } })",
        "require('plug').style({ dashboard = 'SECRET' })",
        "require('plug').tabs({ name = 'two words' })",
        "require('plug').reader({ plugin = 'board' })",
        "require('plug').place({ board = 'other' })",
    ] {
        fs::write(&file, body)?;
        let error = format!("{:#}", profile_error(read(&roots).unwrap_err()));
        assert!(
            error.contains("lua/config/mine.lua") && !error.contains("SECRET"),
            "{error}"
        );
    }
    fs::remove_file(&file)?;
    let outside = home.path().join("outside.lua");
    fs::write(&outside, "return true")?;
    symlink(&outside, &file)?;
    assert!(read(&roots).is_err());
    fs::remove_file(&file)?;
    fs::write(&file, "return true")?;
    symlink("missing", modules.join("options.lua"))?;
    assert!(read(&roots).is_err());
    Ok(())
}
