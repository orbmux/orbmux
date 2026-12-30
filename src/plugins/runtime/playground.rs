//! Interactive, local-only execution of one plugin and its explicit dependencies.

pub(crate) mod scenario;
pub(crate) use super::fixture::Target;
use super::{
    CallbackErrors, Job, Registry, Reply, Roots, Route, Source, Worker, config, connections,
    dashboard, fixture, graph, instances::Instance, reader,
};
use anyhow::{Context, Result, ensure};
use std::{
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

pub(crate) struct Session {
    pub dashboard: dashboard::Snapshot,
    pub tabs: Vec<super::PickerTab>,
    pub query: Option<String>,
    pub owner: String,
    pub targets: Vec<Target>,
    previews: bool,
    events: Vec<connections::FixtureEvent>,
    worker: Worker,
    replies: Receiver<Reply>,
    _private: tempfile::TempDir,
}

fn local_path(path: &Path) -> Result<PathBuf> {
    let mut resolved = PathBuf::new();
    for part in std::path::absolute(path)?.components() {
        if part == Component::ParentDir {
            resolved.pop();
        } else {
            resolved.push(part);
            ensure!(
                !resolved.symlink_metadata()?.is_symlink(),
                "linked playground path"
            );
        }
    }
    ensure!(
        resolved.canonicalize()? == resolved,
        "playground path changed"
    );
    Ok(resolved)
}

fn declarations(
    path: &Path,
    dependencies: &[PathBuf],
) -> Result<(graph::Graph, String, Option<PathBuf>)> {
    let path = local_path(path).with_context(|| format!("plugin {}", path.display()))?;
    let script = if path.is_dir() {
        None
    } else {
        ensure!(
            path.is_file() && path.extension().is_some_and(|ext| ext == "lua"),
            "expected a local plugin directory or .lua file"
        );
        Some(path.clone())
    };
    let root = if let Some(script) = &script {
        let parent = script.parent().context("missing script directory")?;
        if parent.ends_with("plugin") {
            parent.parent().context("missing plugin root")?
        } else {
            parent
        }
    } else {
        &path
    };
    let owner = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| config::valid_plugin_name(name))
        .unwrap_or("playground")
        .to_owned();

    // Construct the graph as data. Paths never become Lua code, and names
    // for dependencies cannot collide with each other or the selected owner.
    let mut input = config::Declarations::default();
    for (index, dependency) in dependencies.iter().enumerate() {
        let dir = local_path(dependency)
            .with_context(|| format!("dependency {}", dependency.display()))?;
        ensure!(dir.is_dir(), "expected a local dependency directory");
        ensure!(
            dir != root
                && input
                    .local_paths
                    .insert(dir.clone(), Some(dir.clone()))
                    .is_none(),
            "duplicate playground checkout"
        );
        let mut node = config::Spec::new(
            format!("{owner}-dependency-{}", index + 1),
            Source::Local(dir.clone()),
            dir,
        );
        node.top_level = false;
        node.dev = Some(true);
        input.specs.push(node);
    }
    let mut node = config::Spec::new(owner.clone(), Source::Local(root.to_owned()), path.clone());
    node.dev = Some(true);
    node.dependencies = Some((0..dependencies.len()).collect());
    input.specs.push(node);
    Ok((graph::resolve(&input), owner, script))
}

fn targets(worker: &Worker, owner: &str) -> Vec<Target> {
    let info = &worker.info;
    let Ok(callbacks) = worker.callbacks(owner) else {
        return Vec::new();
    };
    let registrations = &callbacks.plugin.registrations;
    let mut available = Vec::new();
    for (name, binding) in &info.commands {
        if binding.owner == owner {
            available.push(Target::Command(name.clone()));
        }
    }
    for (key, binding) in &info.keys {
        if binding.owner == owner
            && binding.target.as_ref().is_none_or(|name| {
                info.commands
                    .get(name)
                    .is_some_and(|command| command.owner == owner)
            })
        {
            available.push(Target::Key(key.clone()));
        }
    }
    available.extend(
        registrations
            .dashboards
            .keys()
            .cloned()
            .map(Target::Dashboard),
    );
    available.extend(registrations.readers.keys().cloned().map(Target::Reader));
    available.extend(
        registrations
            .composers
            .keys()
            .cloned()
            .map(Target::Composer),
    );
    if info.statusline.as_deref() == Some(owner) {
        available.push(Target::Statusline);
    }
    available
}

impl Session {
    pub fn open(path: &Path, fixture: Option<&Path>, dependencies: &[PathBuf]) -> Result<Self> {
        let input = fixture::playground(fixture)?;
        let (graph, owner, script) = declarations(path, dependencies)?;
        // Even incidental worker diagnostics have only fresh temporary roots.
        // Do not run full-profile discovery, acquire leases, or install bundles.
        let private = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let roots = Roots {
            config: private.path().join("config"),
            data: private.path().join("data"),
            state: private.path().join("state"),
        };
        // A poll can announce the registry, report a failure for every
        // watch, then send a ready notification. No event batches or lazy
        // activation enter this synchronous worker.
        let (tx, replies) = mpsc::sync_channel(graph.nodes.len() + 4);
        let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
        worker.info.graph = graph;
        worker.info.generation = 1;
        let mut versions = Vec::new();
        for node in &worker.info.graph.nodes {
            let entry = if node.top_level { script.clone() } else { None };
            let (instance, version) = Instance::playground(node, entry)
                .with_context(|| format!("loading {}", node.name))?;
            worker.instances.entries.insert(node.name.clone(), instance);
            versions.push((node.name.clone(), version));
        }
        worker.instances.activate(&owner)?;
        worker.storage_updates(false);
        worker.instances.bindings(&mut worker.info);
        worker.configure_watches();
        for (name, version) in versions {
            ensure!(worker.info.watching.contains(&name), "cannot watch {name}");
            // An edit during setup must still trigger a reload.
            worker.watch_consumed(&name, version);
        }
        let targets = targets(&worker, &owner);
        Ok(Self {
            dashboard: input.dashboard,
            tabs: input.tabs,
            query: input.query,
            previews: input.previews,
            events: input.events,
            owner,
            targets,
            worker,
            replies,
            _private: private,
        })
    }

    pub fn registry(&self) -> &Registry {
        &self.worker.info
    }

    pub fn inspect(&self, panel: Option<u64>) -> super::inspect::Snapshot {
        self.worker.inspect(self.route().pane, panel)
    }

    pub fn messages(&self) -> Vec<super::Message> {
        self.worker.errors.messages.snapshot()
    }

    pub fn route(&self) -> Route {
        Route {
            pane: 1,
            generation: self.registry().generation,
            revision: 0,
        }
    }

    pub fn select(&mut self, target: &Target) -> Result<()> {
        ensure!(
            self.targets.contains(target),
            "unknown playground target {target:?} for {}",
            self.owner
        );
        if !matches!(target, Target::Reader(_) | Target::Composer(_)) {
            if self.previews {
                self.worker
                    .instances
                    .entries
                    .get_mut(&self.owner)
                    .context("plugin unloaded")?
                    .enable_fixture_previews()?;
            }
            let callbacks = self.worker.callbacks(&self.owner)?;
            connections::replay(
                callbacks.plugin,
                callbacks.errors,
                &self.dashboard.threads,
                std::mem::take(&mut self.events),
            )?;
        }
        let role = |name: &String| {
            Some(Ok(config::Dashboard {
                plugin: self.owner.clone(),
                view: name.clone(),
            }))
        };
        let info = &mut self.worker.info;
        match target {
            Target::Dashboard(name) => info.dashboard = role(name),
            Target::Reader(name) => info.reader = role(name),
            Target::Composer(name) => info.composer = role(name),
            _ => {}
        }
        Ok(())
    }

    pub fn dispatch(&mut self, job: Job) -> Result<Vec<Reply>> {
        // In particular, never accept a profile reload, a private reader
        // grant (which checks workspace files), or access to live drafts.
        match &job {
            Job::Reader(_, render)
                if matches!(render.as_ref(), reader::Job::Render(_, _, None, _)) => {}
            Job::Console(_)
            | Job::Foreground(..)
            | Job::Event(super::Event::ThreadStatusChanged(_))
            | Job::Composer(..)
            | Job::PollDev
            | Job::ReloadLocal(_)
            | Job::Dashboard(_)
            | Job::Invoke(..)
            | Job::Key(..)
            | Job::Filter(..)
            | Job::Pick(..)
            | Job::PickTabs(..)
            | Job::PickSelect(..)
            | Job::BufferKey(..)
            | Job::Canvas(..)
            | Job::Regions(..)
            | Job::Statusline(..)
            | Job::Close(_)
            | Job::ClosePanes(_) => {}
            _ => anyhow::bail!("operation unavailable in the playground"),
        }
        self.worker.dispatch(job);
        self.worker.storage_updates(false);
        let replies: Vec<_> = self.replies.try_iter().collect();
        for reply in &replies {
            match reply {
                Reply::Registry(_) | Reply::LocalReload(_) => {
                    self.targets = targets(&self.worker, &self.owner)
                }
                Reply::Error(_, message) => anyhow::bail!("{message}"),
                _ => {}
            }
        }
        Ok(replies)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let worker = &mut self.worker;
        std::mem::take(&mut worker.instances).unload(&worker.roots, &worker.info, &worker.leases);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::runtime::reload;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn synthetic_events_and_previews_only_apply_to_the_chosen_non_layout_target() -> Result<()> {
        let home = tempfile::tempdir()?;
        let script = home.path().join("board.lua");
        let fixture = home.path().join("pane.json");
        fs::write(
            &script,
            r#"
            local count = 0
            orb.on("ThreadStatusChanged", function(row) count = count + 1 end)
            orb.command("Open", function() assert(count == 2) end)
            orb.ui.reader("book", function() return {"transcript"} end)
        "#,
        )?;
        fs::write(
            &fixture,
            r#"{
          "previews":true,"threads":[{"execution_host":"a","thread_id":"b","last_user_message":"synthetic"}],
          "events":[{"name":"ThreadStatusChanged","index":1}]
        }"#,
        )?;
        let mut layout = Session::open(&script, Some(&fixture), &[])?;
        layout.select(&Target::Reader("book".into()))?;
        assert!(!layout.registry().previews[&layout.owner].granted());
        let mut play = Session::open(&script, Some(&fixture), &[])?;
        play.select(&Target::Command("Open".into()))?;
        let old = play.registry().previews[&play.owner].clone();
        assert!(old.granted());
        let row = play.dashboard.threads[0].clone();
        play.dispatch(Job::Event(
            crate::plugins::events::Event::ThreadStatusChanged(row),
        ))?;
        play.dispatch(Job::Invoke(play.route(), "Open".into()))?;
        play.dispatch(Job::ReloadLocal(Box::new(reload::Request {
            name: play.owner.clone(),
            ..Default::default()
        })))?;
        assert!(old.retired());
        assert!(play.registry().previews[&play.owner].granted());
        // A grant alone is never evidence of fixture opt-in.
        let mut other = Session::open(&script, None, &[])?;
        assert!(other.registry().previews[&other.owner].grant());
        other.dispatch(Job::ReloadLocal(Box::new(reload::Request {
            name: other.owner.clone(),
            ..Default::default()
        })))?;
        assert!(!other.registry().previews[&other.owner].granted());
        Ok(())
    }

    #[test]
    fn only_the_requested_script_owns_playground_targets() -> Result<()> {
        let home = tempfile::tempdir()?;
        let root = home.path().join("a 'quoted' checkout");
        let lib = home.path().join("lib");
        fs::create_dir_all(root.join("plugin"))?;
        fs::create_dir_all(lib.join("plugin"))?;
        fs::create_dir_all(lib.join("lua"))?;
        fs::write(root.join("init.lua"), "error('profile')")?;
        fs::write(root.join("plugin/other.lua"), "error('unselected script')")?;
        let script = root.join("plugin/board.lua");
        fs::write(
            &script,
            r#"
            assert(io == nil and os == nil and dofile == nil and loadfile == nil)
            assert(require("helper") == "local")
            orb.command("Open", function() error("only on invocation") end)
            orb.ui.reader("same", function() error("only on draw") end)
            orb.ui.dashboard("same", function() error("only on draw") end)
            orb.ui.composer("same", function() error("only on draw") end)
        "#,
        )?;
        fs::write(
            lib.join("plugin/lib.lua"),
            "orb.command('Lib', function() end)",
        )?;
        fs::write(lib.join("lua/helper.lua"), "return 'local'")?;
        assert!(Session::open(&script, None, &[]).is_err());
        let mut play = Session::open(&script, None, &[lib])?;
        assert_eq!(play.targets.len(), 4);
        assert!(play.select(&Target::Command("Lib".into())).is_err());
        play.select(&Target::Reader("same".into()))?;
        assert!(matches!(play.worker.info.reader, Some(Ok(_))));
        play.select(&Target::Composer("same".into()))?;
        assert!(matches!(play.worker.info.composer, Some(Ok(_))));
        play.select(&Target::Dashboard("same".into()))?;
        assert!(matches!(play.worker.info.dashboard, Some(Ok(_))));
        play.select(&Target::Command("Open".into()))?;
        assert!(
            play.dispatch(Job::Invoke(play.route(), "Open".into()))
                .is_err()
        );
        assert!(play.dispatch(Job::Reload).is_err());
        assert_eq!(play.worker.info.watching.len(), 2);
        assert!(fs::read_dir(play._private.path())?.next().is_none());
        Ok(())
    }

    #[test]
    fn linked_sources_are_never_loaded_and_lazy_modules_are_frozen() -> Result<()> {
        let home = tempfile::tempdir()?;
        let root = home.path().join("board");
        fs::create_dir_all(root.join("plugin"))?;
        fs::create_dir_all(root.join("lua"))?;
        let module = root.join("lua/later.lua");
        fs::write(
            root.join("plugin/board.lua"),
            "orb.command('Open', function() assert(require('later') == 'safe') end)",
        )?;
        fs::write(&module, "return 'safe'")?;
        let mut play = Session::open(&root, None, &[])?;
        fs::write(&module, "error('late change')")?;
        assert!(matches!(
            play.dispatch(Job::Invoke(play.route(), "Open".into()))?
                .as_slice(),
            [Reply::Handled(_)]
        ));
        let link = home.path().join("link");
        symlink(&root, &link)?;
        assert!(Session::open(&link, None, &[]).is_err());
        let linked = root.join("plugin/linked.lua");
        symlink(&module, &linked)?;
        assert!(Session::open(&root, None, &[]).is_err());
        assert!(Session::open(&linked, None, &[]).is_err());
        fs::remove_file(&linked)?;
        fs::hard_link(&module, &linked)?;
        assert!(Session::open(&root, None, &[]).is_err());
        Ok(())
    }

    #[test]
    fn standalone_script_reloads_and_fixture_state_is_per_run() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("board.lua");
        let fixture = dir.path().join("pane.json");
        fs::write(&path, "orb.command('Before', function() end)")?;
        assert!(Session::open(&path, Some(&fixture), &[]).is_err());
        fs::write(
            &fixture,
            r#"{"threads":[{"execution_host":"orb","thread_id":"a"}],"query":"orb/a"}"#,
        )?;
        let mut play = Session::open(&path, Some(&fixture), &[])?;
        assert_eq!(play.query.as_deref(), Some("orb/a"));
        assert_eq!(play.dashboard.sessions[0].address(), "orb/a");
        play.dashboard.threads.clear();
        fs::write(&path, "orb.command('After', function() end)")?;
        let request = reload::Request {
            name: play.owner.clone(),
            ..Default::default()
        };
        let replies = play.dispatch(Job::ReloadLocal(Box::new(request)))?;
        assert!(
            matches!(replies.as_slice(), [Reply::LocalReload(update)] if update.error.is_none()),
            "{replies:?}"
        );
        assert_eq!(play.targets, [Target::Command("After".into())]);
        let private = play._private.path().to_owned();
        drop(play);
        assert!(!private.exists());
        let next = Session::open(&path, Some(&fixture), &[])?;
        assert_eq!(next.dashboard.threads[0].address(), "orb/a");
        let default = Session::open(&path, None, &[])?;
        assert_eq!(default.dashboard.threads[0].address(), "laptop/main");
        assert_eq!(default.dashboard.threads[1].address(), "devbox/main");
        Ok(())
    }
}
