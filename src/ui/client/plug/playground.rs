//! An isolated terminal for a local checkout. Only synthetic session jobs
//! cross this boundary. There is no Api, provider, tmux handoff or editor.
mod board;
mod replay;
mod thread;

use super::*;
use crate::plugins::runtime::{
    Navigation, StatusCounts,
    playground::{Session, Target},
    reload as refresh,
};
use std::sync::Arc;

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("target").args(["command","key","dashboard","reader","composer","statusline"])))]
#[command(
    after_help = "Choose an entry point with j/k and Enter. Ctrl+C exits. Ctrl+R resets the simulation. Saves reload automatically. No live daemon or editor is used."
)]
pub(crate) struct Args {
    /// Local plugin directory or one Lua script.
    path: PathBuf,
    /// Optional JSON fixture in the plug test format.
    #[arg(long, value_name = "FILE")]
    fixture: Option<PathBuf>,
    /// Replay a bounded Lua list of synthetic agent and host events.
    #[arg(long, value_name = "FILE")]
    scenario: Option<PathBuf>,
    /// Run the scenario on a virtual clock and print JSON checkpoints.
    #[arg(long, requires = "scenario")]
    headless: bool,
    /// Terminal width in headless mode (default 80).
    #[arg(long, requires="headless", value_parser=clap::value_parser!(u16).range(1..=512))]
    width: Option<u16>,
    /// Terminal height in headless mode (default 24).
    #[arg(long, requires="headless", value_parser=clap::value_parser!(u16).range(2..=256))]
    height: Option<u16>,
    /// Additional local dependency directory. Repeat for more than one.
    #[arg(long = "dependency", value_name = "DIR")]
    dependencies: Vec<PathBuf>,
    /// Open a registered command.
    #[arg(long, value_name = "NAME")]
    command: Option<String>,
    /// Run a registered mapping.
    #[arg(long)]
    key: Option<String>,
    /// Mount the named dashboard.
    #[arg(long, value_name = "NAME")]
    dashboard: Option<String>,
    /// Open the named reader on a synthetic thread.
    #[arg(long, value_name = "NAME")]
    reader: Option<String>,
    /// Open the named composer with a private temporary draft.
    #[arg(long, value_name = "NAME")]
    composer: Option<String>,
    /// Display the plugin's status line.
    #[arg(long)]
    statusline: bool,
}

impl Args {
    fn target(&self) -> Option<Target> {
        self.command
            .as_deref()
            .map(|name| Target::Command(name.trim_start_matches(':').to_owned()))
            .or_else(|| self.key.clone().map(Target::Key))
            .or_else(|| self.dashboard.clone().map(Target::Dashboard))
            .or_else(|| self.reader.clone().map(Target::Reader))
            .or_else(|| self.composer.clone().map(Target::Composer))
            .or_else(|| self.statusline.then_some(Target::Statusline))
    }
}

fn label(target: &Target) -> String {
    match target {
        Target::Command(name) => format!(":{name}"),
        Target::Key(key) => format!("Mapping {key}"),
        Target::Dashboard(name) => format!("Dashboard {name}"),
        Target::Reader(name) => format!("Reader {name}"),
        Target::Composer(name) => format!("Composer {name}"),
        Target::Statusline => "Status line".to_string(),
    }
}

#[derive(Default)]
struct State {
    menu: usize,
    target: Option<Target>,
    board: board::Board,
    panel: Option<Panel>,
    thread: thread::Thread,
    reading: bool,
    input: Option<query::CommandLine>,
    help: Option<help::Help>,
    diagnostics: Option<diagnostics::Overlay>,
    console: console::Session,
    lua: Option<console::View>,
    timeline: replay::Timeline,
    reset: bool,
    notice: String,
    exit: bool,
}

struct Playground {
    session: Session,
    state: State,
}

impl Playground {
    fn open(args: &Args) -> Result<Self> {
        let session = Session::open(&args.path, args.fixture.as_deref(), &args.dependencies)?;
        ensure!(
            !session.targets.is_empty(),
            "No command, mapping, dashboard, reader, composer or status line registered"
        );
        let target = args
            .target()
            .or_else(|| (session.targets.len() == 1).then(|| session.targets[0].clone()));
        let mut play = Self {
            session,
            state: State::default(),
        };
        if let Some(target) = target {
            play.select(target)?;
        }
        Ok(play)
    }

    fn select(&mut self, target: Target) -> Result<()> {
        self.session.select(&target)?;
        self.state.target = Some(target.clone());
        let route = self.session.route();
        let input = match target {
            Target::Reader(_) | Target::Composer(_) => {
                let row = self
                    .session
                    .dashboard
                    .threads
                    .first()
                    .context("The fixture has no threads")?;
                self.state
                    .thread
                    .open(row, matches!(target, Target::Composer(_)));
                self.state.reading = true;
                return Ok(());
            }
            Target::Dashboard(_) => return self.invoke(Job::Dashboard(route)),
            Target::Command(name) => DashboardInput::Command(name),
            Target::Key(key) => DashboardInput::Key(key),
            Target::Statusline => return Ok(()),
        };
        self.invoke(Job::Foreground(
            route,
            Arc::new(self.session.dashboard.clone()),
            input,
        ))
    }

    fn open_thread(&mut self, address: &str) -> Result<()> {
        let row = self
            .session
            .dashboard
            .threads
            .iter()
            .find(|row| row.address() == address)
            .context("No such synthetic thread")?;
        ensure!(row.online, "Synthetic host is offline");
        self.state.thread.open(row, false);
        self.state.reading = true;
        Ok(())
    }

    fn action(&mut self, action: data::Request) -> Result<()> {
        match action {
            data::Request::ThreadOpen(row) => self.open_thread(&row.address()),
            data::Request::SessionSelect(session) => {
                self.session.dashboard.selected_session = Some(session.address());
                self.state.board.invalidate();
                Ok(())
            }
            _ => anyhow::bail!("Action unavailable in the playground"),
        }
    }

    fn invoke(&mut self, job: Job) -> Result<()> {
        for reply in self.session.dispatch(job)? {
            match reply {
                Reply::BufferOpen(_, id, spec) | Reply::Dashboard(_, id, spec) => {
                    self.state
                        .board
                        .open(id, *spec, self.session.query.as_deref())?;
                }
                Reply::BufferEdit(_, id, revision, replacement) => {
                    let window = self
                        .state
                        .board
                        .window
                        .as_mut()
                        .filter(|w| w.panel == Some(id))
                        .context("The buffer is no longer open")?;
                    if let Some(text) = replacement {
                        window.apply(revision, &text)?;
                    }
                    if let Some(renderer) = &mut window.renderer {
                        renderer.suspend();
                    }
                }
                Reply::Open(_, id, title, owner) => {
                    self.state.panel = Some(Panel::new(id, owner, title, None));
                    self.filter()?;
                }
                Reply::PickerOpen(_, id, title, prompt, query, owner, kind) => {
                    let mut picker = Picker {
                        kind,
                        prompt,
                        ..Default::default()
                    };
                    picker
                        .query
                        .insert(&self.session.query.take().unwrap_or(query));
                    self.state.panel = Some(Panel::new(id, owner, title, Some(picker)));
                    self.filter()?;
                }
                Reply::DashboardAction(_, _, action) => self.action(*action)?,
                Reply::Navigate(_, Navigation::NextThread(status)) => {
                    let address = self
                        .session
                        .dashboard
                        .threads
                        .iter()
                        .find(|row| row.online && row.status == public_status(status))
                        .context("No matching synthetic thread")?
                        .address();
                    self.open_thread(&address)?;
                }
                Reply::Navigate(_, Navigation::Compose) => {
                    let row = self
                        .session
                        .dashboard
                        .threads
                        .first()
                        .context("The fixture has no threads")?;
                    self.state.thread.open(row, true);
                    self.state.reading = true;
                }
                Reply::Navigate(_, Navigation::PreviewTeam(_)) => {
                    self.state.notice = "Team preview only · No agents launched".into()
                }
                Reply::Handled(_) => self.state.notice = "Command finished".into(),
                _ => anyhow::bail!("Unsupported playground response"),
            }
        }
        Ok(())
    }

    fn filter(&mut self) -> Result<()> {
        let Some(panel) = &mut self.state.panel else {
            return Ok(());
        };
        let route = self.session.route();
        let rows = self.session.dashboard.threads.clone();
        let job = match &panel.picker {
            Some(picker) if picker.kind == PickerKind::Tab => Job::PickTabs(
                route,
                panel.id,
                self.session.tabs.clone(),
                picker.query.text.clone(),
            ),
            Some(picker) => Job::Pick(route, panel.id, rows, picker.query.text.clone()),
            None => Job::Filter(route, panel.id, rows),
        };
        for reply in self.session.dispatch(job)? {
            match reply {
                Reply::Filtered(_, _, rows) => panel.update(rows),
                Reply::PickerRows(_, _, rows) => panel.update_picker(rows),
                _ => anyhow::bail!("Expected picker rows"),
            }
        }
        Ok(())
    }

    fn reload(&mut self, name: String, watch: Option<[u8; 32]>) -> Result<()> {
        let mut request = refresh::Request {
            name,
            watch,
            ..Default::default()
        };
        self.state.board.snapshot(&self.session, &mut request);
        self.state.thread.snapshot(&mut request);
        for reply in self.session.dispatch(Job::ReloadLocal(Box::new(request)))? {
            if let Reply::LocalReload(mut update) = reply {
                if let Some(error) = update.error {
                    self.state.notice = error;
                } else if !update.changed.is_empty() {
                    self.state.board.replace(&self.session, &mut update)?;
                    self.state.thread.reloaded(&mut update);
                    self.state.notice = "Reloaded".into();
                }
            }
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<()> {
        for owner in self.state.console.updates() {
            if owner == self.session.owner {
                self.state.board.invalidate();
                self.filter()?;
            }
        }
        let selected = self
            .state
            .target
            .is_none()
            .then(|| self.session.targets.get(self.state.menu).cloned())
            .flatten();
        for reply in self.session.dispatch(Job::PollDev)? {
            match reply {
                Reply::Dev(Some((name, version)), _) => self.reload(name, Some(version))?,
                Reply::Dev(_, Some(message)) => self.state.notice = message,
                _ => {}
            }
        }
        if self.state.target.is_none() {
            self.state.menu = selected
                .and_then(|old| self.session.targets.iter().position(|t| t == &old))
                .unwrap_or_else(|| {
                    self.state
                        .menu
                        .min(self.session.targets.len().saturating_sub(1))
                });
        }
        Ok(())
    }
}

impl Playground {
    fn lua(&mut self, command: command_line::Lua<'_>) -> Result<()> {
        let context = if matches!(command, command_line::Lua::Eval(_))
            && self.state.lua.as_ref().is_none_or(console::View::isolated)
        {
            let (width, height) = size()?;
            crate::plugins::console::Context {
                windows: vec![crate::plugins::console::Window {
                    id: self.session.route().pane,
                    name: Some("playground".into()),
                    focused: true,
                    width: usize::from(width),
                    height: usize::from(height.saturating_sub(1)),
                }],
                threads: console::threads(&self.session.dashboard.threads),
            }
        } else {
            Default::default()
        };
        self.state
            .console
            .open(&mut self.state.lua, command, context, |job| {
                self.session.dispatch(job).map(|_| ())
            });
        Ok(())
    }

    fn key(&mut self, key: KeyEvent) -> Result<()> {
        self.state.notice.clear();
        if let Some(help) = &mut self.state.help {
            if help.key(key) {
                self.state.help = None;
            }
            return Ok(());
        }
        if let Some(view) = &mut self.state.diagnostics {
            if view.key(key, None)? {
                self.state.diagnostics = None;
            }
            return Ok(());
        }
        if let Some(line) = &mut self.state.input {
            match key.code {
                Key::Esc => self.state.input = None,
                Key::Tab => line.complete(self.session.registry(), std::iter::empty()),
                Key::Enter if key.kind == KeyEventKind::Press => {
                    let Some(line) = self.state.input.take().unwrap().finish() else {
                        return Ok(());
                    };
                    match line.trim() {
                        text if matches!(text.split_whitespace().next(), Some("lua" | "Lua")) => {
                            if let Invocation::Lua(command) = command_line::parse(&line)? {
                                self.lua(command)?;
                            }
                        }
                        "q" if self.state.lua.is_some() => self.state.lua = None,
                        _ if self.state.lua.is_some() => {
                            anyhow::bail!("Use :lua chunk, :Lua, :Lua NAME, :Lua reset or :q")
                        }
                        "q" | "quit" => self.state.exit = true,
                        text if text.split_whitespace().next() == Some("help") => {
                            if let Invocation::Help(query) = command_line::parse(text)? {
                                self.state.help = Some(help::Help::new(query));
                            }
                        }
                        "checkhealth" | "Plug health" => {
                            self.state.diagnostics = Some(diagnostics::Overlay::playground_health(
                                self.session.registry(),
                                &self.session.owner,
                            ));
                        }
                        "Inspect" => {
                            let panel = if self.state.reading {
                                None
                            } else if let Some(panel) = &self.state.panel {
                                Some(panel.id)
                            } else {
                                self.state.board.window.as_ref().and_then(|b| b.panel)
                            };
                            self.state.diagnostics = Some(diagnostics::Overlay::playground(
                                self.session.inspect(panel),
                                self.session.owner.clone(),
                            ));
                        }
                        text if text.split_whitespace().next() == Some("Messages") => {
                            if let Invocation::Messages(filter) = command_line::parse(text)? {
                                self.state.diagnostics = Some(diagnostics::Overlay::messages(
                                    self.session.messages(),
                                    filter,
                                ));
                            }
                        }
                        "Play reset" => self.state.reset = true,
                        text if text.starts_with("Play ") => self.play_command(text[5..].trim())?,
                        "Plug reload" => self.reload(self.session.owner.clone(), None)?,
                        text if text.strip_prefix("Plug reload ").is_some_and(|name| {
                            name == self.session.owner
                                || name == self.session.owner.trim_end_matches(".orbmux")
                        }) =>
                        {
                            self.reload(self.session.owner.clone(), None)?;
                        }
                        _ => anyhow::bail!("Use :lua, :Lua, :Play reset, :Plug reload or :q"),
                    }
                }
                _ => {
                    line.edit(key);
                }
            }
            return Ok(());
        }
        if let Some(view) = &mut self.state.lua {
            match view.key(key) {
                console::Effect::Stay => {}
                console::Effect::Close => self.state.lua = None,
                console::Effect::Command => self.state.input = Some(Default::default()),
                console::Effect::Eval(source) => self.lua(command_line::Lua::Eval(&source))?,
            }
            return Ok(());
        }
        if self.state.reading {
            if key.code == Key::Char(':') && !self.state.thread.writing() {
                self.state.input = Some(Default::default());
                return Ok(());
            }
            if self.state.thread.key(key)? {
                self.state.reading = false;
                self.state.exit = self.state.board.window.is_none() && self.state.panel.is_none();
            }
            return Ok(());
        }
        if self.state.target.is_none() {
            match key.code {
                Key::Char('q') | Key::Esc => self.state.exit = true,
                Key::Char(':') => self.state.input = Some(Default::default()),
                _ if self.session.targets.is_empty() => {}
                Key::Char('j') | Key::Down => {
                    self.state.menu = (self.state.menu + 1) % self.session.targets.len()
                }
                Key::Char('k') | Key::Up => {
                    self.state.menu = self
                        .state
                        .menu
                        .checked_sub(1)
                        .unwrap_or(self.session.targets.len() - 1)
                }
                Key::Enter => self.select(self.session.targets[self.state.menu].clone())?,
                _ => {}
            }
            return Ok(());
        }
        if key.code == Key::Char(':')
            && self.state.board.window.is_none()
            && self.state.panel.as_ref().is_none_or(|p| p.picker.is_none())
        {
            self.state.input = Some(Default::default());
            return Ok(());
        }
        if let Some(panel) = &mut self.state.panel {
            if panel.ignore_activation(key) {
                return Ok(());
            }
            match query::selection(key).unwrap_or(key.code) {
                Key::Esc => self.state.exit = true,
                Key::Enter if panel.pending || panel.awaiting_selection => {}
                Key::Up | Key::Down if panel.awaiting_selection => {
                    panel.selected = 0;
                    panel.awaiting_selection = panel.rows.is_empty();
                }
                Key::Enter => {
                    let address = panel
                        .rows
                        .get(panel.selected)
                        .context("No selected result")?
                        .clone();
                    match panel.kind() {
                        PickerKind::Custom => {
                            let id = panel.id;
                            self.state.panel = None;
                            self.invoke(Job::PickSelect(self.session.route(), id, address))?;
                        }
                        PickerKind::Tab => {
                            self.state.notice = "Synthetic tab · no live layout switch".into();
                        }
                        PickerKind::Thread => self.open_thread(&address)?,
                    }
                }
                Key::Down => {
                    panel.selected = (panel.selected + 1).min(panel.rows.len().saturating_sub(1))
                }
                Key::Up => panel.selected = panel.selected.saturating_sub(1),
                _ if panel.picker.is_some() => {
                    if panel.picker.as_mut().unwrap().query.edit(key) {
                        panel.reset_query_results();
                        self.filter()?;
                    }
                }
                Key::Char('j') => {
                    panel.selected = (panel.selected + 1).min(panel.rows.len().saturating_sub(1))
                }
                Key::Char('k') => panel.selected = panel.selected.saturating_sub(1),
                Key::Char('q') => self.state.exit = true,
                _ => {}
            }
            return Ok(());
        }
        let Some(window) = &mut self.state.board.window else {
            if matches!(key.code, Key::Char('q') | Key::Esc) {
                self.state.exit = true;
            }
            return Ok(());
        };
        if key.code == Key::Enter
            && let Some(view) = &window.regions
            && view.live
            && view.prompt.is_none()
        {
            if let Some(address) = view.target(&self.session.dashboard.threads)? {
                self.open_thread(&address)?;
            }
            return Ok(());
        }
        match window.key(key)? {
            buffers::Action::Close => self.state.exit = true,
            buffers::Action::Command => self.state.input = Some(Default::default()),
            buffers::Action::Stay => {}
            buffers::Action::Map(panel, input) => {
                let job = Job::Foreground(
                    self.session.route(),
                    Arc::new(self.session.dashboard.clone()),
                    DashboardInput::Buffer(panel, input),
                );
                self.invoke(job)?;
            }
        }
        Ok(())
    }

    fn paste(&mut self, text: &str) -> Result<()> {
        if let Some(help) = &mut self.state.help {
            help.paste(text);
            return Ok(());
        }
        if self.state.diagnostics.is_some() {
            return Ok(());
        }
        if let Some(line) = &mut self.state.input {
            line.paste(text);
        } else if let Some(view) = &mut self.state.lua {
            view.paste(text);
        } else if self.state.reading {
            self.state.thread.paste(text)?;
        } else if let Some(window) = &mut self.state.board.window {
            window.paste(text)?;
        } else if let Some(panel) = &mut self.state.panel
            && let Some(picker) = &mut panel.picker
            && picker.query.insert(text)
        {
            panel.reset_query_results();
            self.filter()?;
        }
        Ok(())
    }

    fn content(&mut self, w: usize, h: usize) -> Result<Frame> {
        if let Some(help) = &mut self.state.help {
            return Ok(help.frame(w, h, Theme::default()));
        }
        if let Some(view) = &mut self.state.lua {
            return Ok(view.with_command_line(w, h, Theme::default(), &mut self.state.input));
        }
        if let Some(view) = &mut self.state.diagnostics {
            return Ok(view.frame(w, h, Theme::default()));
        }
        if self.state.reading {
            return self.state.thread.frame(&mut self.session, w, h);
        }
        if let Some(panel) = &self.state.panel {
            return Ok(panel.frame(&self.session.dashboard.threads, "", w, h, Theme::default()));
        }
        if self.state.board.window.is_some() {
            let (frame, action) = self.state.board.frame(&mut self.session, w, h)?;
            if let Some(action) = action {
                self.action(action)?;
            }
            return Ok(frame);
        }
        if self.state.target.is_none() {
            if self.session.targets.is_empty() {
                return Ok((vec![clip("No entry points · save to retry", w)], None));
            }
            let items = self.session.targets.iter().map(label).collect::<Vec<_>>();
            return Ok((
                layout::chooser(
                    &["Select an entry point".to_owned()],
                    &items,
                    self.state.menu,
                    &[],
                    &["j/k select", "Enter open", "q exit"],
                    (w, h),
                    Theme::default(),
                ),
                None,
            ));
        }
        if self.state.target == Some(Target::Statusline) {
            let counts = StatusCounts::from_rows(&self.session.dashboard.threads);
            for reply in self
                .session
                .dispatch(Job::Statusline(self.session.route(), counts, w))?
            {
                if let Reply::Statusline(_, result) = reply {
                    return Ok((vec![clip(&result.map_err(anyhow::Error::msg)?, w)], None));
                }
            }
        }
        Ok((vec!["q exit".into()], None))
    }

    fn draw(&mut self, terminal: &mut Terminal) -> Result<()> {
        let (w, h) = size()?;
        let (w, h) = (usize::from(w).max(1), usize::from(h).max(1));
        let (mut lines, mut cursor) = if h > 1 {
            self.content(w, h - 1)
                .unwrap_or_else(|error| (vec![clip(&format!("{error:#}"), w)], None))
        } else {
            (Vec::new(), None)
        };
        lines.truncate(h - 1);
        let title = self.state.target.as_ref().map(label).unwrap_or_default();
        let header = if self.state.lua.is_some() {
            format!("Playground · {title} · Ctrl+C exit")
        } else {
            format!("Playground · {title} · Ctrl+R reset · Ctrl+C exit")
        };
        lines.insert(0, clip(&header, w));
        cursor = cursor
            .map(|(row, col)| (row + 1, col))
            .filter(|&(row, col)| row < h && col < w);
        if h > 1
            && let Some(line) = &self.state.input
        {
            let (input, col) = line.frame(w, Theme::default());
            lines.resize(h, String::new());
            lines[h - 1] = input;
            cursor = Some((h - 1, col));
        } else if h > 1 && self.state.lua.is_none() && !self.state.notice.is_empty() {
            lines.resize(h, String::new());
            lines[h - 1] = clip(&self.state.notice, w);
            cursor = cursor.filter(|&(row, _)| row < h - 1);
        }
        terminal.draw(lines, cursor)
    }
}

pub(crate) fn run(args: Args) -> Result<()> {
    let mut play = Playground::open(&args)?;
    if let Some(path) = &args.scenario {
        if args.headless {
            return play.headless(
                path,
                args.width.unwrap_or(80) as usize,
                args.height.unwrap_or(24) as usize,
            );
        }
        match replay::Timeline::load(path) {
            Ok(clock) => play.state.timeline = clock,
            Err(error) => play.state.notice = format!("{error:#}"),
        }
    }
    let mut terminal = Terminal::open()?;
    let mut next = Instant::now();
    while !play.state.exit {
        if play.state.reset {
            // Cancel delayed events even if the checkout no longer loads.
            play.state.timeline = Default::default();
            play.state.reset = false;
            match Playground::open(&args) {
                Ok(mut reset) => {
                    reset.state.notice = "Playground reset".into();
                    play = reset;
                }
                Err(error) => play.state.notice = format!("{error:#}"),
            }
        }
        if Instant::now() >= next {
            if let Err(error) = play.poll() {
                play.state.notice = format!("{error:#}");
            }
            next = Instant::now() + Duration::from_millis(150);
        }
        if play.state.target.is_some()
            && let Err(error) = play.advance()
        {
            play.state.timeline = Default::default();
            play.state.notice = format!("{error:#}");
        }
        play.draw(&mut terminal)?;
        let deadline = if play.state.target.is_some() {
            play.state
                .timeline
                .deadline()
                .map_or(next, |due| due.min(next))
        } else {
            next
        };
        if !event::poll(deadline.saturating_duration_since(Instant::now()))? {
            continue;
        }
        let result = match event::read()? {
            Event::Resize(..) => {
                terminal.resized();
                continue;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if key.modifiers.contains(KeyModifiers::CONTROL) {
                    match key.code {
                        Key::Char('c') => break,
                        Key::Char('r') if play.state.lua.is_none() => {
                            play.state.reset = true;
                            continue;
                        }
                        _ => {}
                    }
                }
                play.key(key)
            }
            Event::Paste(text) => play.paste(&text),
            _ => Ok(()),
        };
        if let Err(error) = result {
            if let Some(view) = &mut play.state.lua {
                view.error(&error.to_string());
            } else {
                play.state.notice = format!("{error:#}");
            }
        }
    }
    Ok(())
}
