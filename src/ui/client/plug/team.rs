//! A proposal belongs to one pane. Only host availability and defaults refresh.
use super::*;
use crate::plugins::runtime::{Team, TeamMember};

pub(super) struct TeamPreview {
    team: Box<Team>,
    local: String,
    session: String,
    offset: usize,
}

impl TeamPreview {
    pub fn new(team: Box<Team>, local: &str, session: &str, name: &str) -> Self {
        Self {
            team,
            local: local.into(),
            session: format!("Session · {name} ({session})"),
            offset: 0,
        }
    }

    pub fn key(&mut self, key: Key) {
        match key {
            Key::Up | Key::Char('k') => self.offset = self.offset.saturating_sub(1),
            Key::Down | Key::Char('j') => self.offset = self.offset.saturating_add(1),
            Key::Home => self.offset = 0,
            Key::End => self.offset = usize::MAX,
            _ => {}
        }
    }

    fn placement(&self, member: &TeamMember, hosts: &[HostInfo]) -> [String; 2] {
        let host = member.host.as_deref().unwrap_or(&self.local);
        let info = hosts.iter().find(|h| h.host == host);
        let online = info.is_some_and(|h| h.online);
        let status = if hosts.is_empty() {
            "unknown"
        } else if online {
            "online"
        } else {
            "unavailable"
        };
        let provider = match (member.provider, info.and_then(|h| h.default_provider)) {
            (Some(p), _) => p.label().to_owned(),
            (None, Some(p)) if online => format!("{} (default)", p.label()),
            (None, Some(p)) => format!("{} (last known)", p.label()),
            (None, None) => "host default unknown".into(),
        };
        [
            format!("Host · {host} ({status})"),
            format!("Provider · {provider}"),
        ]
    }

    pub fn frame(&mut self, hosts: &[HostInfo], w: usize, h: usize, theme: Theme) -> Frame {
        let margin = layout::gutter(w);
        let width = w - 2 * margin;
        let mut body = layout::wrap(&self.session, width);
        body.extend(layout::wrap("Pair · Developer ↔ Reviewer", width));
        for (role, member) in [
            ("Developer", &self.team.developer),
            ("Reviewer", &self.team.reviewer),
        ] {
            body.push(String::new());
            body.push(layout::paint(&clip(role, width), theme.active_label.bold()));
            body.extend(fields(self.placement(member, hosts), width));
            body.extend(layout::wrap(&member.work, width));
        }

        let mut lines = Vec::new();
        if h >= 2 {
            let hint = if width >= 24 { "Read only" } else { "" };
            let (title, gap, hint) = layout::edges("Team preview", hint, width);
            lines.push(
                layout::paint(&title, theme.active_label.bold()) + &gap + &layout::muted(&hint),
            );
        }
        let room = h - lines.len() - usize::from(h >= 3);
        let max_offset = body.len().saturating_sub(room);
        self.offset = self.offset.min(max_offset);
        lines.extend(body.into_iter().skip(self.offset).take(room));
        if h >= 3 {
            lines.resize(h - 1, String::new());
            let keys = if max_offset > 0 {
                "Esc close   ↑/↓ scroll"
            } else {
                "Esc close"
            };
            lines.push(layout::muted(&clip(keys, width)));
        }
        layout::inset(&mut lines, margin);
        (lines, None)
    }
}
