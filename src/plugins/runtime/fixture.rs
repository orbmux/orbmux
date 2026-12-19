//! A single local plugin and a synthetic pane. No client, config discovery,
//! installation, approvals or connection to an orb.
use super::{
    CallbackErrors, Callbacks, Navigation, Node, PickerRow, Plugin, Request, Source, Status,
    StatusCounts, Summary, TeamMember, View, canvas, source::SourceRoot, store,
};
use crate::{config::valid_id, ui::layout};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path};

pub enum Target {
    Command(String),
    Key(String),
    Statusline,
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
    #[serde(default, deserialize_with = "threads")]
    threads: Vec<Summary>,
    query: Option<String>,
    width: Option<u16>,
    height: Option<u16>,
}

fn threads<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<Summary>, D::Error> {
    Ok(Vec::<Object<Summary>>::deserialize(input)?
        .into_iter()
        .map(|row| row.fields)
        .collect())
}

impl Fixture {
    fn read(path: &Path) -> Result<Self> {
        let bytes = store::read_bounded(path, 1024 * 1024)?;
        let mut fixture = serde_json::from_slice::<Object<Self>>(&bytes)?.fields;
        let mut seen = HashSet::new();
        for (i, row) in fixture.threads.iter_mut().enumerate() {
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
        }
        Ok(fixture)
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Report {
    Buffer {
        name: String,
        editable: bool,
        text: String,
        mappings: std::collections::BTreeMap<char, String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        canvas: Option<canvas::Canvas>,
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

pub fn run(
    path: &Path,
    fixture: &Path,
    target: Target,
    query: Option<String>,
    width: Option<u16>,
) -> Result<impl Serialize> {
    let input = Fixture::read(fixture).with_context(|| format!("fixture {}", fixture.display()))?;
    let width = usize::from(width.or(input.width).unwrap_or(80));
    ensure!(width > 0, "pane width must be positive");
    let height = usize::from(input.height.unwrap_or(24));
    ensure!(height > 0, "pane height must be positive");
    let plugin = load(path).with_context(|| format!("loading {}", path.display()))?;
    let callbacks = Callbacks {
        plugin: &plugin,
        errors: &CallbackErrors::default(),
    };
    let threads = &input.threads;
    let request = match target {
        Target::Command(name) => callbacks.command(name.strip_prefix(':').unwrap_or(&name))?,
        Target::Key(lhs) => callbacks.key(&lhs)?,
        Target::Statusline => {
            let text = callbacks.statusline(StatusCounts::from_rows(threads), width)?;
            return Ok(Report::Statusline {
                text: layout::clip(&text, width),
            });
        }
    };
    Ok(match request {
        Some(Request::Open(View::Buffer(decl))) => Report::Buffer {
            canvas: decl
                .render
                .as_ref()
                .map(|callback| {
                    let input = canvas::Input::new(width, height, StatusCounts::from_rows(threads));
                    callbacks.render(callback, input)
                })
                .transpose()?,
            mappings: decl.descriptions(),
            name: decl.name,
            editable: decl.editable,
            text: decl.text,
        },
        Some(Request::Open(View::Picker {
            title,
            prompt,
            items,
            query: initial,
        })) => {
            let query = query.or(input.query).unwrap_or(initial);
            let rows = callbacks.pick(&items, threads, &query)?;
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
