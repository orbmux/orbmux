//! A single local plugin and a synthetic pane. No client, config discovery,
//! installation, approvals or connection to an orb.
use super::{
    CallbackErrors, Callbacks, Candidates, Navigation, Node, PickerKind, PickerRow, PickerTab,
    Plugin, Request, Source, Status, StatusCounts, Summary, TeamMember, View, canvas, dashboard,
    regions, source::SourceRoot, store,
};
use crate::{config::valid_id, protocol::excerpts::tail, ui::layout};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Command(String),
    Key(String),
    Statusline,
    Dashboard(String),
    Reader(String),
    Composer(String),
}

// Serde also accepts positional arrays for structs. Require named fields
// without losing its checks for unknown and duplicate keys.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, expecting = "a JSON object")]
struct Object<T> {
    #[serde(flatten)]
    fields: T,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fixture {
    #[serde(default, deserialize_with = "objects")]
    threads: Vec<Summary>,
    #[serde(default, deserialize_with = "objects")]
    tabs: Vec<PickerTab>,
    dashboard: Option<dashboard::Snapshot>,
    dashboard_key: Option<char>,
    #[serde(default)]
    previews: bool,
    #[serde(default)]
    events: Vec<super::connections::FixtureEvent>,
    query: Option<String>,
    width: Option<u16>,
    height: Option<u16>,
}

fn objects<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<Object<T>>::deserialize(input)?
        .into_iter()
        .map(|row| row.fields)
        .collect())
}

impl Fixture {
    fn read(path: &Path) -> Result<Self> {
        let bytes = store::read_bounded(path, 1024 * 1024)?;
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut fixture = serde_json::from_slice::<Object<Self>>(bytes)?.fields;
        if let Some(data) = &mut fixture.dashboard {
            if fixture.threads.is_empty() {
                fixture.threads.clone_from(&data.threads);
            } else if data.threads.is_empty() {
                data.threads.clone_from(&fixture.threads);
            }
            Self::check_dashboard(data)?;
        }
        Self::check_threads(&mut fixture.threads, fixture.previews, &mut HashSet::new())?;
        let mut ids = HashSet::new();
        ensure!(fixture.tabs.len() <= 16, "too many tabs");
        ensure!(
            fixture.tabs.iter().filter(|tab| tab.active).count() <= 1,
            "multiple active tabs"
        );
        for tab in &fixture.tabs {
            ensure!(
                valid_id(&tab.id) && ids.insert(&tab.id) && tab.windows > 0,
                "invalid tab"
            );
        }
        Ok(fixture)
    }

    fn check_dashboard(data: &mut dashboard::Snapshot) -> Result<()> {
        let mut hosts = HashSet::new();
        for row in &data.hosts {
            ensure!(
                valid_id(&row.host) && hosts.insert(&row.host),
                "invalid or duplicate host"
            );
        }
        let mut workspaces = HashSet::new();
        for row in &data.workspaces {
            ensure!(
                !row.name.contains(char::is_control) && workspaces.insert(&row.name),
                "invalid or duplicate workspace"
            );
        }
        let mut sessions = HashSet::new();
        for (archived, rows) in [
            (false, &mut data.sessions),
            (true, &mut data.archived_sessions),
        ] {
            for row in rows {
                ensure!(
                    valid_id(&row.session_host) && valid_id(&row.session_id),
                    "invalid session address"
                );
                ensure!(sessions.insert(row.address()), "duplicate session address");
                row.archived = archived;
            }
        }
        let mut seen = HashSet::new();
        Self::check_threads(&mut data.threads, false, &mut seen)?;
        Self::check_threads(&mut data.archived_threads, false, &mut seen)
    }

    fn check_threads(
        rows: &mut [Summary],
        previews: bool,
        seen: &mut HashSet<String>,
    ) -> Result<()> {
        for (i, row) in rows.iter_mut().enumerate() {
            ensure!(
                valid_id(&row.execution_host),
                "threads[{i}]: invalid execution_host"
            );
            ensure!(valid_id(&row.thread_id), "threads[{i}]: invalid thread_id");
            ensure!(
                seen.insert(row.address()),
                "threads[{i}]: duplicate address {}",
                row.address()
            );
            serde_json::from_value::<Status>(serde_json::Value::String(row.status.clone()))
                .with_context(|| format!("threads[{i}]: invalid status"))?;
            ensure!(
                matches!(
                    row.pending_request.as_deref(),
                    None | Some("question" | "approval")
                ),
                "threads[{i}]: expected question or approval for pending_request"
            );
            if row.thread_name.is_empty() {
                row.thread_name.clone_from(&row.thread_id);
            }
            if row.session_host.is_empty() {
                row.session_host.clone_from(&row.execution_host);
            }
            if row.session_id.is_empty() {
                row.session_id.clone_from(&row.thread_id);
            }
            ensure!(
                valid_id(&row.session_host) && valid_id(&row.session_id),
                "threads[{i}]: invalid session address"
            );
            if row.session_name.is_empty() {
                row.session_name.clone_from(&row.session_id);
            }
            for excerpt in [&mut row.last_user_message, &mut row.last_agent_message] {
                *excerpt = excerpt
                    .as_deref()
                    .filter(|_| previews && row.online)
                    .and_then(tail);
            }
        }
        Ok(())
    }
}

pub(super) struct Playground {
    pub dashboard: dashboard::Snapshot,
    pub tabs: Vec<PickerTab>,
    pub query: Option<String>,
    pub previews: bool,
    pub events: Vec<super::connections::FixtureEvent>,
}

pub(super) fn playground(path: Option<&Path>) -> Result<Playground> {
    let input = match path {
        Some(path) => Fixture::read(path)
            // A serde error can quote fixture contents in a terminal diagnostic.
            .map_err(|_| anyhow::anyhow!("could not read or validate the playground fixture"))
            .with_context(|| format!("fixture {}", path.display()))?,
        None => Fixture::parse(br#"{
          "tabs": [
            {"id":"tab-1","name":"main","windows":1,"active":true,
             "workspace_name":"Studio","session_name":"Build"},
            {"id":"tab-2","name":"review","windows":2,
             "workspace_name":"Studio","session_name":"Docs"}
          ],
          "threads": [
            {"execution_host":"laptop","thread_id":"main","thread_name":"Build",
             "session_name":"Build","status":"working","provider":"codex","workspace_name":"Studio"},
            {"execution_host":"devbox","thread_id":"main","thread_name":"Release",
             "session_name":"Release","status":"waiting_for_you","pending_request":"question",
             "provider":"codex","workspace_name":"Studio"},
            {"execution_host":"laptop","thread_id":"docs","thread_name":"Review notes",
             "session_name":"Docs","status":"ready_for_review","provider":"pi","workspace_name":"Studio"}
          ]
        }"#)?,
    };
    Ok(Playground {
        dashboard: input
            .dashboard
            .unwrap_or_else(|| synthetic_dashboard(input.threads)),
        query: input.query,
        tabs: input.tabs,
        previews: input.previews,
        events: input.events,
    })
}

fn synthetic_dashboard(threads: Vec<Summary>) -> dashboard::Snapshot {
    // A threads-only fixture still has enough identity to navigate hosts
    // and sessions. Preserve first appearance and the full session address.
    let mut snapshot = dashboard::Snapshot {
        threads,
        ..Default::default()
    };
    let mut hosts = HashSet::new();
    let mut sessions = HashSet::new();
    let mut workspaces = HashSet::new();
    for row in &snapshot.threads {
        for host in [&row.execution_host, &row.session_host] {
            if hosts.insert(host) {
                snapshot.hosts.push(dashboard::Host {
                    host: host.clone(),
                    online: row.online,
                });
            }
        }
        if sessions.insert((&row.session_host, &row.session_id)) {
            snapshot.sessions.push(dashboard::Session {
                session_host: row.session_host.clone(),
                session_id: row.session_id.clone(),
                session_name: row.session_name.clone(),
                workspace_name: row.workspace_name.clone(),
                online: row.online,
                archived: false,
                deletion_pending: false,
            });
        }
        if !row.workspace_name.is_empty() && workspaces.insert(&row.workspace_name) {
            snapshot.workspaces.push(dashboard::Workspace {
                name: row.workspace_name.clone(),
            });
        }
    }
    snapshot.workspace = snapshot.workspaces.first().map(|row| row.name.clone());
    snapshot.selected_session = snapshot.sessions.first().map(dashboard::Session::address);
    snapshot
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Report {
    Reader,
    Composer,
    DashboardAction(dashboard::Request),
    Buffer {
        name: String,
        editable: bool,
        text: String,
        mappings: std::collections::BTreeMap<char, String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        canvas: Option<canvas::Canvas>,
        #[serde(skip_serializing_if = "Option::is_none")]
        regions: Option<regions::Layout>,
        #[serde(skip_serializing_if = "Option::is_none")]
        panels: Option<Box<dashboard::panels::Panels>>,
    },
    Statusline {
        text: String,
    },
    Picker {
        title: String,
        prompt: String,
        rows: Vec<PickerRow>,
    },
    Threads {
        title: String,
        rows: Vec<String>,
    },
    TeamPreview {
        developer: TeamMember,
        reviewer: TeamMember,
    },
    NextThread {
        status: Status,
    },
    Compose,
    Handled,
}

fn load(path: &Path) -> Result<Plugin> {
    let path = std::path::absolute(path)?;
    let (root, source, origin) = if path.is_dir() {
        let root = path.canonicalize()?;
        (root.clone(), Source::Local(path), root)
    } else {
        ensure!(
            path.is_file() && path.extension().is_some_and(|ext| ext == "lua"),
            "expected a local plugin directory or .lua file"
        );
        let parent = path.parent().context("missing script directory")?;
        // A selected plugin/foo.lua can require its own lua/ modules. It
        // never implicitly executes the other scripts in plugin/.
        let root = if parent.ends_with("plugin") {
            parent.parent().context("missing plugin root")?
        } else {
            parent
        };
        (root.canonicalize()?, Source::Personal(path.clone()), path)
    };
    let name = origin
        .file_name()
        .context("expected a local plugin path")?
        .to_string_lossy()
        .into_owned();
    let node = Node::new(name, source, origin);
    Plugin::load(&node, vec![SourceRoot::local(root)], 1)
}

// The fixture has no asynchronous worker. Deliver the same pending
// snapshots between its synthetic actions and before drawing a result.
fn storage_updates(callbacks: &Callbacks<'_>, view: Option<uuid::Uuid>) -> Result<()> {
    let result = super::storage::notify(
        callbacks.plugin,
        &view.into_iter().collect(),
        false,
        &callbacks.errors.messages,
    );
    ensure!(!result.failed, "Storage watch failed");
    Ok(())
}

pub fn run(
    path: &Path,
    fixture: &Path,
    target: Target,
    query: Option<String>,
    width: Option<u16>,
) -> Result<impl Serialize> {
    let checking_layout = matches!(target, Target::Reader(_) | Target::Composer(_));
    let input = Fixture::read(fixture)
        .map_err(|error| {
            if checking_layout {
                // Serde diagnostics can quote arbitrary input fields.
                anyhow::anyhow!("could not read or validate the layout fixture")
            } else {
                error
            }
        })
        .with_context(|| format!("fixture {}", fixture.display()))?;
    let width = usize::from(width.or(input.width).unwrap_or(80));
    ensure!(width > 0, "pane width must be positive");
    let height = usize::from(input.height.unwrap_or(24));
    ensure!(height > 0, "pane height must be positive");
    let home = matches!(target, Target::Dashboard(_));
    ensure!(
        home || input.dashboard_key.is_none(),
        "dashboard_key requires --dashboard"
    );
    let snapshot = input
        .dashboard
        .or_else(|| {
            home.then(|| dashboard::Snapshot {
                threads: input.threads.clone(),
                ..Default::default()
            })
        })
        .map(Arc::new);
    let plugin = load(path).with_context(|| format!("loading {}", path.display()))?;
    let callbacks = Callbacks {
        plugin: &plugin,
        errors: &CallbackErrors::default(),
    };
    let threads = &input.threads;
    // Reader and composer checks use only synthetic metadata. Even an excerpt grant
    // or an event callback could otherwise put fixture data into this VM.
    if !checking_layout {
        storage_updates(&callbacks, None)?;
        if input.previews {
            plugin.previews.grant();
        }
        super::connections::replay(&plugin, callbacks.errors, threads, input.events)?;
        storage_updates(&callbacks, None)?;
    }
    let (request, action) = match target {
        Target::Command(name) => {
            callbacks.command(name.strip_prefix(':').unwrap_or(&name), snapshot.clone())?
        }
        Target::Key(lhs) => callbacks.key(&lhs, snapshot.clone())?,
        Target::Dashboard(name) => (
            Some(Request::Open(View::Buffer(Box::new(
                callbacks.dashboard(&name)?,
            )))),
            None,
        ),
        Target::Composer(name) => {
            ensure!(
                plugin.registrations.composers.contains_key(&name),
                "missing composer {name}"
            );
            callbacks
                .composer_fixture(&name, width, height)
                .map_err(|_| {
                    anyhow::anyhow!("composer {name} failed or returned an invalid layout")
                })?;
            return Ok(Report::Composer);
        }
        Target::Reader(name) => {
            ensure!(
                plugin.registrations.readers.contains_key(&name),
                "missing reader {name}"
            );
            callbacks.reader_check(&name).map_err(|_| {
                anyhow::anyhow!("reader {name} failed or returned an invalid layout")
            })?;
            return Ok(Report::Reader);
        }
        Target::Statusline => {
            let text = callbacks.statusline(StatusCounts::from_rows(threads), width)?;
            return Ok(Report::Statusline {
                text: layout::clip(&text, width),
            });
        }
    };
    let view = match &request {
        Some(Request::Open(View::Buffer(decl))) => decl.view_id,
        _ => None,
    };
    storage_updates(&callbacks, view)?;
    if let Some(action) = action {
        return Ok(Report::DashboardAction(action));
    }
    Ok(match request {
        Some(Request::Open(View::Buffer(decl))) => {
            ensure!(
                input.dashboard_key.is_none() || decl.regions.is_some(),
                "dashboard_key requires regions"
            );
            let canvas = canvas::Input::new(width, height, StatusCounts::from_rows(threads));
            let query = decl
                .filter
                .then(|| query.or(input.query).unwrap_or_default());
            Report::Buffer {
                canvas: decl
                    .render
                    .as_ref()
                    .map(|callback| callbacks.render(callback, canvas))
                    .transpose()?,
                regions: if decl.regions.is_some() {
                    let view = regions::Input {
                        dashboard: if home { snapshot } else { None },
                        width,
                        height: canvas.height,
                        initial: true,
                        selected: None,
                        movement: None,
                        query,
                        threads: if decl.threads {
                            input.threads
                        } else {
                            Vec::new()
                        },
                    };
                    let mut result = render_regions(&callbacks, &decl, view, input.dashboard_key)?;
                    if let Some(action) = result.action.take() {
                        return Ok(Report::DashboardAction(*action));
                    }
                    Some(result)
                } else {
                    None
                },
                mappings: decl.descriptions(),
                panels: decl.panels,
                name: decl.name,
                editable: decl.editable,
                text: decl.text,
            }
        }
        Some(Request::Open(View::Picker {
            title,
            prompt,
            items,
            query: initial,
            kind,
            ..
        })) => {
            let query = query.or(input.query).unwrap_or(initial);
            let candidates = match kind {
                PickerKind::Thread => Candidates::Threads(threads),
                PickerKind::Custom => Candidates::Custom(threads),
                PickerKind::Tab => Candidates::Tabs(&input.tabs),
            };
            let rows = callbacks.pick(&items, candidates, &query)?;
            Report::Picker {
                title,
                prompt,
                rows,
            }
        }
        Some(Request::Open(View::Threads { title, filter })) => Report::Threads {
            title,
            rows: callbacks.filter(&filter, threads)?,
        },
        Some(Request::Navigate(Navigation::PreviewTeam(team))) => Report::TeamPreview {
            developer: team.developer,
            reviewer: team.reviewer,
        },
        Some(Request::Navigate(Navigation::NextThread(status))) => Report::NextThread { status },
        Some(Request::Navigate(Navigation::Compose)) => Report::Compose,
        None => Report::Handled,
    })
}

// Replay one local key against the selected region, with a fresh callback
// scope between the initial draw, the mapping and the resulting redraw.
fn render_regions(
    callbacks: &Callbacks<'_>,
    decl: &super::buffers::Declaration,
    mut view: regions::Input,
    key: Option<char>,
) -> Result<regions::Layout> {
    view.prepare(decl);
    let Some(key) = key else {
        return callbacks.regions(decl, view);
    };
    let initial = callbacks.regions(decl, view.clone())?;
    view.initial = false;
    view.selected = initial.selected;
    let (_, action) = dashboard::run(&callbacks.plugin.lua, view.dashboard.clone(), true, || {
        callbacks.move_region(decl, &mut view, key, &initial.regions)
    })?;
    storage_updates(callbacks, decl.view_id)?;
    let mut next = callbacks.regions(decl, view)?;
    next.action = action.map(Box::new);
    Ok(next)
}
