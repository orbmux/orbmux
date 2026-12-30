use orbmux_core as model;

#[path = "../src/ui/answers.rs"]
mod answers;
#[path = "../src/ui/dashboard.rs"]
mod dashboard;
#[path = "../src/ui/layout.rs"]
mod layout;
#[path = "../src/questions.rs"]
mod questions;
#[path = "../src/ui/thread.rs"]
mod thread;

use clap::builder::styling::{Ansi256Color, AnsiColor, Style};
use dashboard::Panel;
use layout::Theme;
use model::lifecycle::{PendingRequest, Readings, RequestId, RequestKind, Status, ThreadSummary};
use thread::{Anchor, Entry, ThreadView};
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

fn callback(status: Status) -> ThreadSummary {
    ThreadSummary {
        archived: false,
        session_host: "buildbox".into(),
        session_id: "s1".into(),
        session_name: "oauth".into(),
        execution_host: "devbox".into(),
        thread_id: "t1".into(),
        thread_name: "OAuth callback".into(),
        provider: Some("Codex".into()),
        status,
        activity: Some("Callback test failed".into()),
        activity_at: Some(42),
        pending_request: None,
        result_id: None,
        readings: Readings {
            model: Some("gpt-5.4".into()),
            effort: Some("high".into()),
            context_used: Some(32_000),
            context_limit: Some(128_000),
            context_percent: None,
        },
    }
}

const SESSION: Panel<'_> = Panel::Session {
    host: "buildbox",
    id: "s1",
};
const HOST: Panel<'_> = Panel::Host("devbox");
const STATUSES: [(Status, &str); 8] = [
    (Status::Parked, "Parked"),
    (Status::Working, "working..."),
    (Status::WaitingForYou, "* Waiting for you"),
    (Status::TurnFinished, "Turn finished"),
    (Status::Failed, "Failed"),
    (Status::Interrupted, "Interrupted"),
    (Status::ReadyForReview, "Ready for review"),
    (Status::Done, "Done"),
];

#[test]
fn session_and_host_rows_keep_task_and_literal_status_together() {
    for width in [36, 112] {
        for panel in [SESSION, HOST] {
            for (status, expected) in STATUSES {
                let rows = dashboard::render(
                    &[callback(status)],
                    panel,
                    None,
                    width,
                    54,
                    Theme::default(),
                );
                assert!(
                    rows.lines()
                        .any(|l| l.contains("OAuth callback") && l.contains(expected)),
                    "{rows}"
                );
                assert!(rows.contains("Codex") && rows.contains("devbox"), "{rows}");
                assert!(
                    rows.contains("Callback test failed") && rows.contains("12s ago"),
                    "{rows}"
                );
            }
        }
    }
}

fn approval(turn: &str, id: RequestId) -> PendingRequest {
    PendingRequest {
        kind: RequestKind::Approval,
        turn_id: turn.into(),
        id,
        text: "Start the test database?".into(),
        approval_choices: Default::default(),
    }
}

fn color_theme() -> Theme {
    Theme {
        active_label: AnsiColor::Yellow.on_default(),
        prompt: AnsiColor::Cyan.on_default(),
        status_colors: true,
        ..Theme::default()
    }
}

// A terminal may receive SGR styling and line breaks, but no other control sequences.
fn plain(frame: &str) -> String {
    let mut out = String::new();
    let mut chars = frame.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            assert_eq!(chars.next(), Some('['));
            loop {
                match chars.next() {
                    Some('m') => break,
                    Some('0'..='9' | ';') => (),
                    other => panic!("unexpected terminal command: {other:?}"),
                }
            }
        } else {
            assert!(c == '\n' || !c.is_control(), "unexpected control: {c:?}");
            out.push(c);
        }
    }
    out
}

#[test]
fn only_the_status_cell_changes_color_even_in_selected_and_wrapped_rows() {
    let styles = [
        Style::new().dimmed(),
        AnsiColor::Cyan.on_default(),
        AnsiColor::Yellow.on_default().bold(),
        AnsiColor::BrightBlue.on_default(),
        AnsiColor::Red.on_default().bold(),
        Ansi256Color(208).on_default(),
        AnsiColor::Magenta.on_default().bold(),
        AnsiColor::Green.on_default(),
    ];
    for ((status, label), style) in STATUSES.into_iter().zip(styles) {
        let mut thread = callback(status);
        thread.thread_name = format!("修復 {label}");
        thread.activity = Some(format!("Reported {label}"));
        for (panel, width) in [(SESSION, 120), (HOST, 24), (SESSION, 10)] {
            for selection in [None, Some(("devbox", "t1"))] {
                let render = |theme| {
                    dashboard::render(
                        std::slice::from_ref(&thread),
                        panel,
                        selection,
                        width,
                        54,
                        theme,
                    )
                };
                let color = render(color_theme());
                let mono = render(Theme::default());
                assert_eq!(plain(&color), plain(&mono));
                let selected = selection.is_some();
                let accent = if selected { style.invert() } else { style };
                for part in layout::wrap(label, width) {
                    let painted = layout::paint(&part, accent);
                    assert_eq!(color.matches(&painted).count(), 1, "{color:?}");
                    if style.get_fg_color().is_some() {
                        assert!(!mono.contains(&painted), "{mono:?}");
                    }
                }
                if width == 120 {
                    let row = color.lines().nth(1).unwrap();
                    assert!(row.contains(&format!("修復 {label}")), "{row:?}");
                    let (_, tail) = row.split_once(&layout::paint(label, accent)).unwrap();
                    assert_eq!(tail.starts_with("\x1b[7m"), selected, "{row:?}");
                    assert!(plain(tail).contains("12s ago"));
                }
            }
        }
    }
}

#[test]
fn panels_filter_and_select_by_both_parts_of_the_key_after_a_rename() {
    let remote = callback(Status::Working);
    let mut local = callback(Status::Parked);
    local.execution_host = "buildbox".into();
    let mut foreign = callback(Status::Done);
    foreign.session_host = "other".into(); // Same session ID, different owner.
    foreign.thread_id = "t2".into();
    foreign.session_name = "release".into();
    let mut rows = [remote, local, foreign];
    let selected = Some(("devbox", "t1"));
    for title in ["OAuth callback", "Renamed task"] {
        rows[0].thread_name = title.into();
        for (panel, included, excluded) in [(SESSION, "Parked", "Done"), (HOST, "Done", "Parked")] {
            let view = dashboard::render(&rows, panel, selected, 112, 54, color_theme());
            let line = view.lines().find(|l| l.contains("working...")).unwrap();
            assert!(
                line.contains(title) && line.starts_with("\x1b[7m"),
                "{line}"
            );
            let other = view.lines().find(|l| l.contains(included)).unwrap();
            assert!(!other.contains("\x1b[7m"), "{other}");
            assert!(!view.contains(excluded), "{view}");
            assert_eq!(plain(line).find("working..."), plain(other).find(included));
        }
    }
    let empty = dashboard::render(&rows, Panel::Host("absent"), None, 50, 54, Theme::default());
    assert!(empty.contains("No threads") && !empty.contains("Callback"));
}

#[test]
fn waiting_rows_keep_the_decision_visible_after_other_activity() {
    let mut summary = callback(Status::WaitingForYou);
    summary.pending_request = Some(approval("turn2", RequestId::Number(7.into())));
    for (kind, label) in [
        (RequestKind::Question, "Question"),
        (RequestKind::Approval, "Approval"),
    ] {
        summary.pending_request.as_mut().unwrap().kind = kind;
        for panel in [SESSION, HOST] {
            for (now, age) in [
                (41, "0s ago"),
                (54, "12s ago"),
                (162, "2m ago"),
                (3_642, "1h ago"),
            ] {
                let view = dashboard::render(
                    std::slice::from_ref(&summary),
                    panel,
                    None,
                    40,
                    now,
                    Theme::default(),
                );
                for detail in [
                    label,
                    "Start the test database?",
                    "Callback test failed",
                    age,
                ] {
                    assert!(view.contains(detail), "missing {detail:?} in {view}");
                }
            }
        }
    }
    summary.activity_at = None;
    assert!(!dashboard::render(&[summary], HOST, None, 42, 54, Theme::default()).contains("ago"));
}

#[test]
fn stopped_repairs_keep_the_reason_check_and_failure_on_both_dashboard_rows() {
    let mut summary = callback(Status::WaitingForYou);
    summary.activity =
        Some("Turn allowance exhausted\nFailed · expired callback\nHTTP 403 instead of 200".into());
    for panel in [SESSION, HOST] {
        for width in [32, 80] {
            let frame = dashboard::render(
                std::slice::from_ref(&summary),
                panel,
                None,
                width,
                54,
                Theme::default(),
            );
            for detail in [
                "Turn allowance exhausted",
                "Failed · expired callback",
                "HTTP 403 instead of 200",
            ] {
                assert!(frame.contains(detail), "{frame}");
            }
        }
    }
}

#[test]
fn rows_fit_terminal_cells_and_provider_text_cannot_emit_terminal_commands() {
    let mut thread = callback(Status::WaitingForYou);
    thread.thread_name = "修復 e\u{301} 👩‍💻 callback retries for all sessions".into();
    thread.activity = Some("First\nsecond\tbell\x07\x1b[2J".into());
    for width in 0..=120 {
        let frame = dashboard::render(
            std::slice::from_ref(&thread),
            SESSION,
            Some(("devbox", "t1")),
            width,
            54,
            color_theme(),
        );
        for line in plain(&frame).lines() {
            assert!(line.width() <= width, "{width} cells: {line:?}");
        }
        if width >= 24 {
            assert!(
                frame.contains("修復") && frame.contains("* Waiting for you"),
                "{frame}"
            );
        }
    }
}

fn agent(text: &str) -> Entry {
    Entry::Agent(text.into())
}

#[test]
fn saved_and_queued_inputs_keep_their_labels_and_the_right_send_hint() {
    let summary = callback(Status::Parked);
    let entries = [
        Entry::Labeled("Queued".into(), "A follow-up from the user".into()),
        Entry::Draft("Inspect the callback".into()),
    ];
    let view = ThreadView::default().render(&summary, &entries, 50, 20, Theme::default(), &[]);
    let text = plain(&view.lines.join("\n"));
    let lines: Vec<_> = text.lines().map(str::trim).collect();
    assert!(
        lines
            .windows(2)
            .any(|w| w == ["Queued", "A follow-up from the user"])
    );
    assert!(
        lines
            .windows(2)
            .any(|w| w == ["Parked draft", "Inspect the callback"])
    );
    assert!(text.contains("Enter send draft"));
}

fn tool(summary: &str, output: &str) -> Entry {
    Entry::Tool {
        summary: summary.into(),
        output: output.into(),
    }
}

fn filler(n: usize) -> Vec<Entry> {
    (0..n)
        .map(|i| agent(&format!("Background line {i:02}")))
        .collect()
}

#[test]
fn reader_uses_the_same_status_and_viewing_client_theme_in_both_widths() {
    let entries = [
        Entry::User("Handle expired links.".into()),
        agent("I’ll trace the callback."),
    ];
    let view = ThreadView::default();
    for width in [36, 112] {
        for (status, expected) in STATUSES {
            let summary = callback(status);
            let mono = view.render(&summary, &entries, width, 22, Theme::default(), &[]);
            let color = view.render(&summary, &entries, width, 22, color_theme(), &[]);
            let text = plain(&mono.lines.join("\n"));
            assert_eq!(plain(&color.lines.join("\n")), text);
            let heading = text.lines().find(|line| !line.trim().is_empty()).unwrap();
            assert!(heading.trim_end().ends_with("devbox"));
            assert_eq!(heading.contains("/ oauth"), width >= 64);
            for label in [
                "OAuth callback",
                "devbox",
                expected,
                "You",
                "Codex",
                "Handle expired links.",
                "I’ll trace the callback.",
                "›",
            ] {
                assert!(text.contains(label), "{text}");
            }
            assert!(color.lines.iter().any(|l| l.contains(&format!(
                "{}OAuth callback",
                color_theme().active_label.bold()
            ))));
            assert!(
                color
                    .lines
                    .iter()
                    .any(|l| l.contains(&format!("{}›", color_theme().prompt.bold())))
            );
            assert!(
                color
                    .lines
                    .iter()
                    .any(|l| l.trim_start() == "I’ll trace the callback.")
            );
            assert_eq!(mono.cursor, None);
        }
    }
}

#[test]
fn opening_matches_the_original_request_before_a_result_or_later_updates() {
    let mut summary = callback(Status::WaitingForYou);
    let id = Uuid::from_u128(9);
    summary.result_id = Some(id);
    let open = approval("turn2", RequestId::Number(7.into()));
    let mut old_turn = approval("turn1", RequestId::Number(7.into()));
    old_turn.text = "Stale turn".into();
    let mut string_id = approval("turn2", RequestId::Text("7".into()));
    string_id.text = "Different JSON ID".into();
    let mut entries = vec![Entry::Result {
        id,
        text: "Previous submission".into(),
        findings: vec![],
    }];
    entries.extend(filler(20));
    entries.push(Entry::Request(open.clone()));
    entries.push(agent("Waiting on the current numeric request."));
    entries.extend(filler(5));
    entries.push(Entry::Request(old_turn));
    entries.push(Entry::Request(string_id));
    entries.extend(filler(25));
    summary.pending_request = Some(open);
    let mut view = ThreadView::default();
    let frame = view.render(&summary, &entries, 44, 15, Theme::default(), &[]);
    let text = frame.lines.join("\n");
    for item in [
        "Permission requested on devbox",
        "Start the test database?",
        "1 Allow once",
        "2 Decline",
    ] {
        assert!(text.contains(item), "{text}");
    }
    assert!(
        text.contains("Waiting on the current numeric request."),
        "{text}"
    );
    assert!(!text.contains("[Accept]") && !text.contains("line 24"));
    assert!(
        matches!(&frame.anchor, Anchor::Request(r) if r.turn_id == "turn2" && r.id == RequestId::Number(7.into()))
    );
    assert_eq!(frame.cursor, None);
    view.scroll_by(&frame, isize::MAX);
    let scrolled = view.render(&summary, &entries, 44, 15, Theme::default(), &[]);
    assert!(matches!(scrolled.anchor, Anchor::Offscreen));
    view.focus_attention();
    assert_eq!(
        view.render(&summary, &entries, 44, 15, Theme::default(), &[])
            .lines,
        frame.lines
    );
}

#[test]
fn review_opens_the_current_version_and_an_accepted_or_intermediate_turn_follows_the_tail() {
    let id = Uuid::from_u128(9);
    let mut summary = callback(Status::ReadyForReview);
    summary.result_id = Some(id);
    let mut entries = vec![Entry::Result {
        id: Uuid::from_u128(8),
        text: "Obsolete result".into(),
        findings: vec![],
    }];
    entries.extend(filler(30));
    entries.push(Entry::Result {
        id,
        text: "All 4 callback tests passed.".into(),
        findings: vec![],
    });
    entries.extend(filler(20));
    let view = ThreadView::default();
    let frame = view.render(&summary, &entries, 40, 14, Theme::default(), &[]);
    let text = frame.lines.join("\n");
    assert!(
        text.contains("All 4 callback tests passed.") && text.contains("[Accept]"),
        "{text}"
    );
    assert!(!text.contains("Obsolete result") && !text.contains("line 19"));
    assert!(matches!(frame.anchor, Anchor::Review(version) if version == id));
    for status in [Status::Done, Status::TurnFinished] {
        summary.status = status;
        let frame = view.render(&summary, &entries, 40, 14, Theme::default(), &[]);
        assert!(matches!(frame.anchor, Anchor::Latest));
        assert!(frame.lines.join("\n").contains("Background line 19"));
        assert!(!frame.lines.join("\n").contains("[Accept]"));
    }
}

#[test]
fn a_short_reader_keeps_the_question_and_answer_key_above_other_details() {
    let mut summary = callback(Status::WaitingForYou);
    let question = PendingRequest {
        kind: RequestKind::Question,
        turn_id: "turn3".into(),
        id: RequestId::Text("suite".into()),
        text: "Which suite?\n- Unit\n- Integration".into(),
        approval_choices: Default::default(),
    };
    summary.pending_request = Some(question.clone());
    let mut entries = vec![Entry::Request(question)];
    entries.extend(filler(20));
    let mut view = ThreadView::default();
    let render = |v: &ThreadView| {
        v.render(
            &summary,
            &entries,
            36,
            8,
            Theme::default(),
            &["/ commands".into(), "Esc dashboard".into()],
        )
    };
    let first = render(&view);
    let text = plain(&first.lines.join("\n"));
    for label in [
        "Which suite?",
        "- Unit",
        "- Integration",
        "i or Enter to answer",
    ] {
        assert!(text.contains(label), "{text}");
    }
    view.scroll_by(&first, isize::MAX);
    let scrolled = render(&view);
    assert!(matches!(scrolled.anchor, Anchor::Offscreen));
    let text = plain(&scrolled.lines.join("\n"));
    assert!(
        text.contains("Which suite?") && text.contains("Background line 19"),
        "{text}"
    );
    view.request_arrived();
    assert_eq!(render(&view).lines, first.lines);
}

#[test]
fn answer_selection_stays_visible_in_short_panes_and_uses_the_configured_reply_key() {
    let mut summary = callback(Status::WaitingForYou);
    let request = PendingRequest {
        kind: RequestKind::Question,
        turn_id: "turn3".into(),
        id: RequestId::Text("suite".into()),
        text: "One more thing.\nWhich suite?\n- Unit\n- Integration".into(),
        approval_choices: Default::default(),
    };
    summary.pending_request = Some(request.clone());
    let question = questions::Question {
        id: None,
        title: "Which suite?".into(),
        options: ["Unit", "Integration"]
            .into_iter()
            .map(|label| questions::Choice {
                label: label.into(),
                description: String::new(),
            })
            .collect(),
    };
    let mut view = ThreadView::default();
    view.reply_key = Some('e');
    view.answers
        .push(answers::Answers::new(request.clone(), vec![question]).unwrap());
    let mut entries = vec![Entry::Request(request)];
    entries.extend(filler(20));
    let render = |view: &ThreadView, h| view.render(&summary, &entries, 38, h, color_theme(), &[]);
    let full = plain(&render(&view, 20).lines.join("\n"));
    assert!(
        full.contains("One more thing.") && full.contains("e answer"),
        "{full}"
    );
    assert_eq!(full.matches("Which suite?").count(), 1);
    let short = view.render(
        &summary,
        &entries,
        40,
        10,
        color_theme(),
        &[
            "Esc interrupt".into(),
            "/ commands".into(),
            "Backspace dashboard".into(),
        ],
    );
    let short = plain(&short.lines.join("\n"));
    for label in [
        "Which suite?",
        "› Unit",
        "- Integration",
        "Write your own…",
        "j/k choose",
    ] {
        assert!(short.contains(label), "{short}");
    }
    for label in ["Unit", "Integration", "Write your own…"] {
        let frame = render(&view, 8);
        assert!(matches!(frame.anchor, Anchor::Request(_)));
        let text = plain(&frame.lines.join("\n"));
        assert!(text.contains(&format!("› {label}")), "{text}");
        assert!(text.lines().all(|l| l.width() <= 38));
        view.answers[0].move_by(1);
    }
    let frame = render(&view, 8);
    view.scroll_by(&frame, isize::MAX);
    assert!(matches!(render(&view, 8).anchor, Anchor::Offscreen));
}

#[test]
fn async_groups_send_a_single_readable_answer_and_can_retry_the_final_step() {
    let request = PendingRequest {
        kind: RequestKind::Question,
        turn_id: "turn3".into(),
        id: RequestId::Text("group".into()),
        text: "Which branch?\nWhich suite?".into(),
        approval_choices: Default::default(),
    };
    let questions = ["Which branch?", "Which suite?"]
        .into_iter()
        .map(|title| questions::Question {
            id: None,
            title: title.into(),
            options: vec![],
        })
        .collect();
    let mut answers = answers::Answers::new(request, questions).unwrap();
    assert!(answers.answer("main".into()).unwrap().is_none());
    for text in ["unit", "both"] {
        let reply = answers.answer(text.into()).unwrap().unwrap();
        assert_eq!(reply, format!("Which branch? main\nWhich suite? {text}"));
    }
}

#[test]
fn edits_an_inline_answer_without_losing_the_transcript_or_request_id() {
    let mut summary = callback(Status::WaitingForYou);
    summary.pending_request = Some(PendingRequest {
        kind: RequestKind::Question,
        turn_id: "turn3".into(),
        id: RequestId::Text("7".into()),
        text: "Which suite?".into(),
        approval_choices: Default::default(),
    });
    // The summary can arrive before the transcript entry for the request.
    let entries = [agent("I can run either suite.")];
    let mut view = ThreadView::default();
    view.draft = Some("callback ✓".into());
    let frame = view.render(&summary, &entries, 38, 17, color_theme(), &[]);
    let text = plain(&frame.lines.join("\n"));
    assert!(
        text.contains("Which suite?")
            && text.contains("I can run either suite.")
            && text.contains("Enter send"),
        "{text}"
    );
    assert!(
        matches!(frame.anchor, Anchor::Request(r) if r.turn_id == "turn3" && r.id == RequestId::Text("7".into()))
    );
    let (row, col) = frame.cursor.unwrap();
    assert_eq!(plain(&frame.lines[row]).trim_end(), " › callback ✓");
    assert_eq!(col, " › callback ✓".width());
    assert!(!text.contains("Allow once"));
}

#[test]
fn a_resolved_permission_shows_the_decision_before_the_next_reply() {
    let summary = callback(Status::TurnFinished);
    let request = approval("turn", RequestId::Text("run".into()));
    let entries = [
        Entry::Request(request),
        Entry::Notice("You declined this request.".into()),
        agent("I skipped the test run."),
    ];
    for width in [40, 90] {
        let frame =
            ThreadView::default().render(&summary, &entries, width, 24, Theme::default(), &[]);
        let text = plain(&frame.lines.join("\n"));
        let (before, after) = text.split_once("You declined this request.").unwrap();
        assert!(before.contains("Start the test database?"));
        assert!(after.contains("I skipped the test run."));
        assert!(!text.contains("1 Allow once"));
        assert!(matches!(frame.anchor, Anchor::Latest));
    }
}

#[test]
fn failure_and_interruption_keep_the_partial_reply_and_outcome_in_order() {
    for (status, outcome) in [
        (Status::Failed, Entry::Failed("Provider exited".into())),
        (
            Status::Interrupted,
            Entry::Interrupted("Stopped by user".into()),
        ),
    ] {
        let summary = callback(status);
        let entries = [
            Entry::User("Trace this".into()),
            agent("Partial reply…"),
            outcome,
        ];
        let frame = ThreadView::default().render(&summary, &entries, 40, 18, Theme::default(), &[]);
        let text = frame.lines.join("\n");
        let reason = if status == Status::Failed {
            "Provider exited"
        } else {
            "Stopped by user"
        };
        let plain = plain(&text);
        assert_eq!(
            plain.lines().filter(|l| l.trim() == status.label()).count(),
            1
        );
        let outcome = format!("{}\n", status.label());
        assert!(
            plain
                .split_once(&outcome)
                .unwrap()
                .1
                .trim_start()
                .starts_with(reason)
        );
        assert!(text.find("Trace this").unwrap() < text.find("Partial reply…").unwrap());
        assert!(
            text.find("Partial reply…").unwrap() < text.find(reason).unwrap(),
            "{text}"
        );
    }
}

#[test]
fn first_prompt_padding_preserves_layout_and_stays_out_of_cached_history() {
    let mut summary = callback(Status::Parked);
    summary.activity = None;
    summary.activity_at = None;
    summary.readings = Readings::default();
    let mut view = ThreadView::default();
    view.first_prompt = true;
    for draft in [None, Some(String::new())] {
        view.draft = draft;
        let render =
            |previous| view.render_cached(&summary, &[], (80, 24), color_theme(), &[], previous);
        let plain = render(None);
        let mut decorated = render(None);
        decorated.paint_padding(80, |lines, width| {
            assert_eq!(width, 76);
            assert!(lines.iter().all(String::is_empty));
            lines.fill("⣿".into());
        });
        assert_eq!(decorated.cursor, plain.cursor);
        assert_eq!(decorated.page_rows, plain.page_rows);
        assert_eq!(decorated.at_bottom(), plain.at_bottom());
        assert!(matches!(decorated.anchor, Anchor::Latest));
        for (i, row) in decorated.lines.iter().enumerate() {
            if (5..20).contains(&i) {
                assert_eq!(row, "  ⣿");
            } else {
                assert_eq!(row, &plain.lines[i]);
            }
        }
        assert_eq!(render(Some(decorated)).lines, plain.lines);
    }
}

#[test]
fn redraw_reuses_wrapping_but_updates_the_editor_viewport_and_tool_details() {
    let summary = callback(Status::Working);
    let entries = [
        tool("Ran tests", "details"),
        agent("an answer that wraps on narrow screens"),
    ];
    let mut view = ThreadView::default();
    let frame = view.render(&summary, &entries, 60, 26, Theme::default(), &[]);
    let mut previous = Some(frame);
    view.draft = Some("new draft".into());
    for (width, height) in [(60, 26), (60, 18), (23, 24), (0, 0), (50, 26)] {
        let cached = view.render_cached(
            &summary,
            &entries,
            (width, height),
            Theme::default(),
            &[],
            previous,
        );
        let fresh = view.render(&summary, &entries, width, height, Theme::default(), &[]);
        assert_eq!(cached.lines, fresh.lines);
        assert_eq!(cached.cursor, fresh.cursor);
        previous = Some(cached);
    }
    view.toggle_tools(0);
    let expanded = view.render_cached(
        &summary,
        &entries,
        (50, 26),
        Theme::default(),
        &[],
        previous,
    );
    assert!(expanded.lines.join("\n").contains("details"));
    assert_eq!(expanded.nearest_tools(&entries), Some(0));
}

#[test]
fn legacy_shell_activity_stays_in_expanded_details() {
    let mut summary = callback(Status::Working);
    let command = "/usr/bin/zsh -lc 'echo marker\nmore' (completed)";
    summary.activity = Some(command.into());
    let entries = [tool(command, ""), agent("The answer.")];
    let mut view = ThreadView::default();
    let render = |v: &ThreadView| {
        v.render(&summary, &entries, 80, 25, Theme::default(), &[])
            .lines
            .join("\n")
    };
    let collapsed = render(&view);
    assert!(collapsed.contains("Shell command (completed)"));
    assert!(collapsed.contains("The answer."));
    assert!(!collapsed.contains("marker"));
    view.toggle_tools(0);
    assert_eq!(render(&view).matches("marker").count(), 1);
}

#[test]
fn only_consecutive_tools_collapse_and_each_group_expands_independently() {
    let summary = callback(Status::Working);
    let entries = [
        tool("Edited handler", "diff for handler"),
        tool("Ran callback tests", "4 passed"),
        agent("Now the full suite."),
        tool("Ran sign-in suite", "12 passed"),
    ];
    let mut view = ThreadView::default();
    let render = |v: &ThreadView| {
        v.render(&summary, &entries, 46, 25, Theme::default(), &[])
            .lines
            .join("\n")
    };
    let collapsed = render(&view);
    assert!(
        collapsed.contains("▸ 2 actions")
            && collapsed.contains("▸ 1 action")
            && collapsed.contains("Ran callback tests"),
        "{collapsed}"
    );
    assert!(!collapsed.contains("4 passed") && !collapsed.contains("12 passed"));
    let first = view
        .render(&summary, &entries, 46, 25, Theme::default(), &[])
        .nearest_tools(&entries);
    assert_eq!(first, Some(0));
    view.toggle_tools(first.unwrap());
    let opened = render(&view);
    assert!(
        opened.contains("│   Edited handler")
            && opened.contains("diff for handler")
            && opened.contains("4 passed")
            && !opened.contains("12 passed")
    );
    view.toggle_tools(3);
    assert!(render(&view).contains("12 passed"));
    view.toggle_tools(0);
    assert!(!render(&view).contains("diff for handler"));
}

#[test]
fn expanding_activity_includes_offscreen_and_incoming_groups() {
    let summary = callback(Status::Working);
    let mut entries = vec![tool("Check setup", "Setup complete")];
    entries.extend(filler(20));
    entries.push(tool("Run tests", "Tests passed"));
    let mut view = ThreadView::default();
    let render =
        |v: &ThreadView, log: &[Entry]| v.render(&summary, log, 80, 18, Theme::default(), &[]);
    let frame = render(&view, &entries);
    assert!(!frame.lines.join("\n").contains("Check setup"));
    view.toggle_all_tools(&frame);
    entries.extend([agent("One more check"), tool("Lint", "No warnings")]);
    let tail = render(&view, &entries);
    assert!(tail.at_bottom());
    let text = tail.lines.join("\n");
    assert!(text.contains("Tests passed") && text.contains("No warnings"));

    view.scroll_by(&tail, -100);
    let top = render(&view, &entries);
    assert!(top.lines.join("\n").contains("Setup complete"));
    view.toggle_all_tools(&top);
    let closed = render(&view, &entries);
    assert!(!closed.at_bottom());
    assert!(!closed.lines.join("\n").contains("Setup complete"));
    view.scroll_to_bottom();
    let text = render(&view, &entries).lines.join("\n");
    assert!(!text.contains("Tests passed") && !text.contains("No warnings"));
}

#[test]
fn scrolled_transcript_stays_put_while_a_stream_grows_then_resumes_following() {
    let summary = callback(Status::Working);
    let mut entries = filler(40);
    let mut view = ThreadView::default();
    let render =
        |v: &ThreadView, log: &[Entry]| v.render(&summary, log, 40, 12, Theme::default(), &[]);
    let live = render(&view, &entries);
    assert!(live.at_bottom());
    assert!(live.lines.join("\n").contains("line 39"));
    view.scroll_by(&live, -12);
    let earlier = render(&view, &entries).lines;
    assert!(!earlier.join("\n").contains("line 39"));
    if let Some(Entry::Agent(text)) = entries.last_mut() {
        text.push_str("\nStreamed continuation");
    }
    entries.push(agent("A later turn"));
    let frozen = render(&view, &entries);
    assert!(!frozen.at_bottom());
    assert_eq!(frozen.lines, earlier);
    // A taller pane can show the last line even with a saved scroll position.
    let taller = view.render(&summary, &entries, 40, 48, Theme::default(), &[]);
    assert!(taller.at_bottom());
    view.scroll_to_bottom();
    let resumed = render(&view, &entries);
    assert!(resumed.at_bottom());
    let tail = resumed.lines.join("\n");
    assert!(
        tail.contains("Streamed continuation") && tail.contains("A later turn"),
        "{tail}"
    );
}

#[test]
fn readings_belong_to_the_displayed_thread_in_reader_and_composer() {
    let mut first = callback(Status::Working);
    let mut second = callback(Status::Working);
    second.thread_id = "t2".into();
    second.readings = Readings {
        model: Some("local-chat".into()),
        ..Default::default()
    };
    let entries = [agent("Checking the callback.")];
    for width in [36, 112] {
        let mut view = ThreadView::default();
        for draft in [None, Some("Run again".into())] {
            view.draft = draft;
            first.readings.context_used = Some(32_000);
            let render = |s: &ThreadSummary| {
                view.render(s, &entries, width, 17, Theme::default(), &[])
                    .lines
                    .join("\n")
            };
            let one = render(&first);
            for field in ["gpt-5.4", "high effort", "32k / 128k", "25% used"] {
                assert!(one.contains(field), "{one}");
            }
            let two = render(&second);
            assert!(
                two.contains("local-chat") && two.contains("effort —") && two.contains("context —"),
                "{two}"
            );
            assert!(!two.contains("25%") && !two.contains("gpt-5.4"));
            first.readings.context_used = Some(16_000);
            assert!(render(&first).contains("12.5% used"));
        }
    }
}

#[test]
fn partial_readings_preserve_zero_units_and_an_explicit_provider_percentage() {
    let mut s = callback(Status::Working);
    for (used, limit, pct, expected, expected_pct) in [
        (Some(0), Some(128_000), None, "0 / 128k", Some("0% used")),
        (Some(14_000), None, None, "14k tokens used", None),
        (None, Some(128_000), None, "128k token limit", None),
        (Some(3), Some(0), None, "3 / 0", None),
        (None, None, Some(0.0), "context —", Some("0% used")),
        (
            Some(32_000),
            Some(128_000),
            Some(91.5),
            "32k / 128k",
            Some("91.5% used"),
        ),
    ] {
        s.readings.context_used = used;
        s.readings.context_limit = limit;
        s.readings.context_percent = pct;
        let text = ThreadView::default()
            .render(&s, &[], 80, 12, Theme::default(), &[])
            .lines
            .join("\n");
        assert!(text.contains(expected), "{text}");
        if let Some(pct) = expected_pct {
            assert!(text.contains(pct), "{text}");
        } else {
            assert!(!text.contains('%'), "{text}");
        }
    }
}

#[test]
fn tiny_and_resized_panes_keep_every_grapheme_and_cursor_within_the_frame() {
    let mut s = callback(Status::Working);
    s.thread_name = "لالا · 修復 e\u{301} 👩‍💻".into();
    s.session_name = "oauth\x1b[2J".into();
    s.provider = Some("Codex\x07".into());
    let entries = [
        Entry::User("Read\n\n  two\tpaths".into()),
        tool("read ✓", "一二\n\x1b[2J"),
        agent("I’ll keep 👩‍💻 and e\u{301} together."),
    ];
    let mut view = ThreadView::default();
    view.toggle_tools(1);
    view.draft = Some("  résumé\n承認 👩‍💻 e\u{301}\n".into());
    for width in 0..=96 {
        for height in [0, 1, 2, 4, 8, 17, 24] {
            let frame = view.render(&s, &entries, width, height, color_theme(), &[]);
            assert_eq!(frame.lines.len(), if width == 0 { 0 } else { height });
            for line in &frame.lines {
                let line = plain(line);
                assert!(line.width() <= width, "{width}×{height}: {line:?}");
            }
            if width > 0 && height > 0 {
                let (row, col) = frame.cursor.unwrap();
                assert!(
                    row < height && col < width,
                    "{width}×{height}: ({row},{col})"
                );
            } else {
                assert_eq!(frame.cursor, None);
            }
        }
    }
}

#[test]
fn wrapping_a_draft_keeps_typed_spaces_and_the_insertion_cursor() {
    let s = callback(Status::TurnFinished);
    let mut view = ThreadView::default();
    for (draft, last_line, col) in [
        ("aaaaaaa   ", "  ", 2),
        ("界界界界", "", 0),
        ("👩‍💻\n  e\u{301} ", "  e\u{301} ", 4),
    ] {
        view.draft = Some(draft.into());
        let frame = view.render(&s, &[], 10, 32, Theme::default(), &[]);
        let (row, column) = frame.cursor.unwrap();
        let line = plain(&frame.lines[row]);
        assert_eq!(column, col, "{draft:?}");
        assert!(
            line.starts_with(last_line) && line.trim_end() == last_line.trim_end(),
            "{draft:?}: {line:?}"
        );
    }
}

#[test]
fn scrolling_back_keeps_the_same_entry_when_tool_details_above_it_reflow() {
    let s = callback(Status::Working);
    let mut entries = vec![tool(
        "Read test log",
        &"a long line of test output\n".repeat(8),
    )];
    entries.extend(filler(50));
    let mut view = ThreadView::default();
    let frame = view.render(&s, &entries, 60, 14, Theme::default(), &[]);
    view.scroll_by(&frame, -45);
    let before = view.render(&s, &entries, 60, 14, Theme::default(), &[]);
    let first_visible = before
        .lines
        .iter()
        .find(|line| line.contains("Background line"))
        .unwrap();
    view.toggle_tools(0);
    let resized = view.render(&s, &entries, 34, 15, color_theme(), &[]);
    assert_eq!(
        resized
            .lines
            .iter()
            .find(|line| line.contains("Background line")),
        Some(first_visible)
    );
}

#[test]
fn long_drafts_leave_the_readings_and_latest_reply_on_screen() {
    let s = callback(Status::Working);
    let entries = [agent("Latest reply")];
    let mut view = ThreadView::default();
    view.draft = Some(format!("{}last line", "One more paragraph.\n".repeat(100)));
    let frame = view.render(&s, &entries, 38, 15, color_theme(), &[]);
    let (row, col) = frame.cursor.unwrap();
    assert_eq!(plain(&frame.lines[row]).trim_end(), " last line");
    assert_eq!(col, " last line".width());
    let screen = plain(&frame.lines.join("\n"));
    for item in ["Latest reply", "high effort", "25% used", "last line"] {
        assert!(screen.contains(item), "{screen}");
    }
}

#[test]
fn a_real_lifecycle_summary_keeps_failed_checks_distinct_from_provider_failure() {
    use model::{State, ThreadContext};
    use serde_json::json;
    let mut state = State::new(
        "devbox/t1".into(),
        None,
        ThreadContext {
            session_host: "buildbox".into(),
            session_id: "s1".into(),
            session_name: "oauth".into(),
            thread_name: "Callback".into(),
            directory: "/workspace".into(),
        },
    );
    for event in [
        json!({"event":"started","provider":"Codex"}),
        json!({"event":"text_delta","text":"I traced it as far as"}),
        json!({"event":"activity","text":"Callback test failed"}),
    ] {
        state
            .apply("turn1", serde_json::from_value(event).unwrap())
            .unwrap();
    }
    let working = state.summary();
    let now = working.activity_at.unwrap() + 12;
    let log = [agent(&state.turns[0].reply)];
    let reader = ThreadView::default().render(&working, &log, 40, 16, Theme::default(), &[]);
    assert!(reader.lines.join("\n").contains("Callback test failed"));
    for panel in [SESSION, HOST] {
        let rows = dashboard::render(
            std::slice::from_ref(&working),
            panel,
            None,
            90,
            now,
            Theme::default(),
        );
        assert!(
            rows.contains("working...")
                && rows.contains("Callback test failed")
                && rows.contains("12s ago"),
            "{rows}"
        );
    }
    state
        .apply(
            "turn1",
            serde_json::from_value(json!({"event":"failed","error":"process exited"})).unwrap(),
        )
        .unwrap();
    let failed = state.summary();
    let entries = [agent(&state.turns[0].reply)];
    let text = ThreadView::default()
        .render(&failed, &entries, 38, 16, Theme::default(), &[])
        .lines
        .join("\n");
    assert!(
        text.contains("Failed")
            && text.contains("I traced it as far as")
            && text.contains("process exited"),
        "{text}"
    );
}

#[test]
fn a_small_split_keeps_occupied_tokens_and_the_window_limit_labeled() {
    let s = callback(Status::Working);
    let view = ThreadView::default();
    for width in [20, 24] {
        let frame = view.render(&s, &[], width, 20, Theme::default(), &[]);
        let text = frame.lines.join("\n");
        for field in ["32k tokens used", "128k token limit", "25% used"] {
            assert!(text.contains(field), "{text}");
        }
    }
}

#[test]
fn harness_preview() {
    let mut s = callback(Status::ReadyForReview);
    let id = Uuid::from_u128(42);
    s.result_id = Some(id);
    s.activity = Some("All 4 callback tests passed.".into());
    let entries = [
        Entry::User("Handle expired sign-in links.".into()),
        agent("I’ll trace the callback, then test the expired-link case."),
        tool("Edited handler", "src/callback.rs"),
        tool("Edited tests", "tests/callback.rs"),
        tool("Ran callback tests", "4 passed"),
        agent("Expired links now offer a fresh sign-in link."),
        Entry::Result {
            id,
            text: "All 4 callback tests passed.".into(),
            findings: vec![],
        },
    ];
    let selected = Some(("devbox", "t1"));
    let dashboard = dashboard::render(
        std::slice::from_ref(&s),
        SESSION,
        selected,
        96,
        54,
        Theme::default(),
    );
    let screen = ThreadView::default().render(&s, &entries, 40, 24, color_theme(), &[]);
    let transcript = plain(&screen.lines.join("\n"));
    let mut remaining = transcript.as_str();
    for part in [
        "You",
        "Handle expired sign-in links.",
        "Codex",
        "▸ 3 actions",
        "Expired links",
        "Result",
        "All 4 callback tests passed.",
        "[Accept]",
        "›",
        "gpt-5.4",
        "25% used",
    ] {
        remaining = remaining
            .split_once(part)
            .unwrap_or_else(|| panic!("missing {part:?} in {transcript}"))
            .1;
    }
    println!("{dashboard}\n\n{}", screen.lines.join("\n"));
}

#[test]
fn dashboard_columns_match_across_session_groups_and_pane_widths() {
    let mut first = callback(Status::Working);
    first.session_name = "orbmux".into();
    first.execution_host = first.session_host.clone();
    first.thread_name = "Session indexing".into();
    first.activity = None;
    let mut second = first.clone();
    second.session_host = "devbox".into();
    second.execution_host = "devbox".into();
    second.session_name = "oauth".into();
    second.thread_name = "Retry token expiry".into();
    second.status = Status::WaitingForYou;
    second.activity_at = Some(52);
    let mut parked = first.clone();
    parked.session_host = "laptop".into();
    parked.execution_host = parked.session_host.clone();
    parked.thread_name = "Plan".into();
    parked.status = Status::Parked;
    parked.activity_at = None;
    let rows = [first, second, parked];
    for width in [60, 80, 94] {
        let mut tabs = Vec::new();
        for (s, elapsed) in rows.iter().zip(["12s ago", "2s ago", "—"]) {
            let scope = Panel::Session {
                host: &s.session_host,
                id: &s.session_id,
            };
            let (lines, selection) = dashboard::panel_rows(
                scope.threads(&rows).zip(0..),
                scope,
                dashboard::ThreadFocus {
                    selected: Some((&s.execution_host, &s.thread_id)),
                    current: None,
                },
                width,
                54,
                Theme::default(),
                |_| None,
            );
            assert_eq!(
                plain(&lines[0]),
                format!("{} / {}", s.session_host, s.session_name)
            );
            assert_eq!(selection, Some(1..2));
            let row = plain(&lines[1]);
            assert_eq!(row.width(), width);
            assert!(
                row.trim_start()
                    .starts_with(&format!("[0] {}", s.thread_name))
            );
            let column = |label: &str| row.split_once(label).unwrap().0.width();
            let status = column(s.status.label());
            let time = column(elapsed);
            let provider = column("Codex");
            assert!(status < time && time < provider, "{row}");
            tabs.push((status, time, provider));
        }
        assert!(tabs.iter().all(|tab| tab == &tabs[0]), "{tabs:?}");
    }
}

#[test]
fn narrow_panels_move_provider_and_details_after_the_last_activity_time() {
    let mut thread = callback(Status::WaitingForYou);
    thread.thread_name = "修復 callback retries for all sessions".into();
    thread.pending_request = Some(approval("turn2", RequestId::Number(7.into())));
    for panel in [SESSION, HOST] {
        for width in [24, 36, 48, 80] {
            let frame = plain(&dashboard::render(
                std::slice::from_ref(&thread),
                panel,
                None,
                width,
                86_442,
                Theme::default(),
            ));
            let mut rest = frame.as_str();
            for label in [
                "修復",
                "* Waiting for you",
                "1d ago",
                "Codex",
                "Approval",
                "Callback test failed",
            ] {
                rest = rest
                    .split_once(label)
                    .unwrap_or_else(|| panic!("missing {label} in {frame}"))
                    .1;
            }
            assert_eq!(frame.matches("1d ago").count(), 1);
            if width >= 48 {
                assert!(frame.lines().nth(1).unwrap().contains("1d ago"), "{frame}");
            }
        }
    }
}

#[test]
fn model_uses_spare_space_without_displacing_activity_or_repeating_status() {
    let mut thread = callback(Status::TurnFinished);
    thread.activity = Some("Turn finished".into());
    thread.execution_host = thread.session_host.clone();
    thread.readings.model = Some("gpt-5.4\x1b[2J".into());
    for width in [60, 96] {
        let frame = plain(&dashboard::render(
            std::slice::from_ref(&thread),
            SESSION,
            None,
            width,
            54,
            Theme::default(),
        ));
        assert_eq!(frame.matches("Turn finished").count(), 1, "{frame}");
        assert_eq!(frame.lines().count(), 3, "{frame}");
        assert_eq!(frame.contains("gpt-5.4"), width == 96, "{frame}");
    }
    thread.status = Status::Working;
    thread.activity = Some("Running tests".into());
    let frame = plain(&dashboard::render(
        &[thread],
        SESSION,
        None,
        88,
        54,
        Theme::default(),
    ));
    assert!(
        frame.lines().nth(1).unwrap().contains("Running tests"),
        "{frame}"
    );
    assert!(!frame.contains("gpt-5.4"), "{frame}");
}

#[test]
fn conversation_places_the_banded_prompt_and_context_meter_under_the_exchange() {
    let s = callback(Status::Working);
    let entries = [
        Entry::User("Check the callback.".into()),
        agent("Running the tests."),
    ];
    for width in [50, 98] {
        let frame = ThreadView::default().render(&s, &entries, width, 24, color_theme(), &[]);
        let screen = plain(&frame.lines.join("\n"));
        let rows: Vec<_> = screen.lines().map(str::trim).collect();
        assert!(
            rows.windows(2)
                .any(|w| w == ["│ You", "│ Check the callback."])
        );
        let prompt = rows.iter().position(|s| s.starts_with('›')).unwrap();
        assert!(rows[..prompt].contains(&"working..."));
        assert!(rows[prompt - 1].chars().all(|c| c == '─'));
        assert_eq!(rows[prompt + 1], rows[prompt - 1]);
        let model = rows.iter().position(|r| r.contains("gpt-5.4")).unwrap();
        let context = rows
            .iter()
            .position(|r| r.contains("━━──── context 32k / 128k (25% used)"))
            .unwrap();
        assert!(model > prompt);
        assert_eq!(context, model + usize::from(width == 50));
    }
}

#[test]
fn chooser_selection_and_name_cursor_fit_the_available_cells() {
    let choices: Vec<_> = ["infra", "Orbmux", "New workspace…"]
        .map(String::from)
        .into();
    for w in [8, 24, 50] {
        let rows = layout::chooser(
            &["Workspaces".into()],
            &choices,
            2,
            &[],
            &["Enter switch"],
            (w, 4),
            color_theme(),
        );
        let selected = rows
            .iter()
            .find(|row| plain(row).starts_with("› "))
            .unwrap();
        assert!(plain(selected).starts_with("› New"));
        assert_eq!(plain(selected).width(), w);
        let (rows, cursor) = layout::name_form(
            "New workspace…",
            "Workspace name",
            "billing 界",
            "Enter create",
            w,
            8,
            color_theme(),
        );
        let (row, col) = cursor.unwrap();
        assert!(row < rows.len() && col < w);
        let input = plain(&rows[row]);
        assert_eq!(input.trim_end().width(), col);
        assert!(input.trim_end().ends_with('界'));
    }
}

#[test]
fn command_approvals_show_the_operation_and_retain_unfamiliar_permission_fields() {
    let mut s = callback(Status::WaitingForYou);
    let mut request = approval("turn", RequestId::Number(1.into()));
    let mut details = serde_json::json!({"itemId":"internal-ref","reason":"Check sign-in","command":"cargo test","cwd":"/work"});
    for extended in [false, true] {
        if extended {
            details["additionalPermissions"] = serde_json::json!({"network":true});
        }
        request.text = format!(
            "Allow this command?\n{}",
            serde_json::to_string_pretty(&details).unwrap()
        );
        s.pending_request = Some(request.clone());
        let frame = ThreadView::default().render(&s, &[], 90, 28, color_theme(), &[]);
        let screen = plain(&frame.lines.join("\n"));
        for field in [
            "Check sign-in",
            "cargo test",
            "/work",
            "1 Allow once",
            "2 Decline",
        ] {
            assert!(screen.contains(field), "{screen}");
        }
        assert_eq!(screen.contains("internal-ref"), extended);
        assert_eq!(screen.contains("additionalPermissions"), extended);
    }
}

#[test]
fn independent_reader_layouts_keep_a_history_anchor_when_new_entries_precede_it() {
    use thread::{ReaderLayout, Region};
    let summary = callback(Status::Working);
    let mut entries = filler(48);
    let mut reading = ThreadView::default();
    let following = ThreadView::default();
    let custom = ReaderLayout {
        above: vec![Region::Text("Book".into())],
        below: vec![Region::Divider, Region::Header],
    };
    let render = |view: &ThreadView, log: &[Entry]| {
        view.render_layout(
            &summary,
            log,
            (50, 16),
            Theme::default(),
            &[],
            (None, Some(&custom)),
        )
    };
    let first = render(&reading, &entries);
    reading.scroll_by(&first, -16);
    let frozen = render(&reading, &entries);
    let (entry, line) = reading.scroll_anchor().unwrap();
    entries.insert(0, Entry::Notice("New delivery".into()));
    reading.remap(|i| Some(i + 1));
    assert_eq!(reading.scroll_anchor(), Some((entry + 1, line)));
    for i in 1..=4 {
        if let Some(Entry::Agent(text)) = entries.last_mut() {
            text.push_str(&format!("\nDelta {i}"));
        }
        let tail = render(&following, &entries);
        assert!(tail.at_bottom() && tail.lines.join("\n").contains(&format!("Delta {i}")));
        let older = render(&reading, &entries);
        assert_eq!(older.lines, frozen.lines);
        assert!(older.lines[0].contains("Book"));
        assert!(!older.at_bottom());
    }
}

#[test]
fn short_reader_yields_decorations_to_host_decisions() {
    use thread::{ReaderLayout, Region};
    let mut summary = callback(Status::WaitingForYou);
    summary.pending_request = Some(PendingRequest {
        kind: RequestKind::Question,
        turn_id: "turn3".into(),
        id: RequestId::Text("suite".into()),
        text: "Which suite?\n- Unit\n- Integration".into(),
        approval_choices: Default::default(),
    });
    let rows = ReaderLayout {
        above: vec![Region::Text("Custom".into()); 7],
        below: vec![Region::Text("More".into()); 4],
    };
    let view = ThreadView::default();
    let frame = view.render_layout(
        &summary,
        &[],
        (36, 8),
        Theme::default(),
        &[],
        (None, Some(&rows)),
    );
    let text = frame.lines.join("\n");
    assert!(
        text.contains("Which suite?")
            && text.contains("- Integration")
            && text.contains("i or Enter to answer"),
        "{text}"
    );
    assert!(matches!(frame.anchor, Anchor::Request(_)));
    for height in 1..=5 {
        let tiny = view.render_layout(
            &summary,
            &[],
            (36, height),
            Theme::default(),
            &[],
            (None, Some(&rows)),
        );
        if !tiny.lines.join("\n").contains("Which suite?") {
            assert!(matches!(tiny.anchor, Anchor::Offscreen));
        }
    }
}

#[test]
fn custom_reader_and_composer_keep_the_destination_and_private_caret_on_resize() {
    use thread::{ComposerRow, ReaderLayout, Region};
    let summary = callback(Status::TurnFinished);
    let reader = ReaderLayout {
        above: vec![Region::Text("Book".into())],
        below: vec![Region::Divider],
    };
    let mut view = ThreadView::default();
    view.draft = Some("first\n界here\nlast".into());
    view.draft_caret = Some("first\n界".len());
    view.composer.rows = vec![
        ComposerRow::Text("My reply".into()),
        ComposerRow::Control("external"),
        ComposerRow::Editor,
        ComposerRow::Control("draft"),
    ];
    for width in [36, 72] {
        for height in 1..=18 {
            let frame = view.render_layout(
                &summary,
                &[],
                (width, height),
                color_theme(),
                &[],
                (None, Some(&reader)),
            );
            let text = plain(&frame.lines.join("\n"));
            let (row, col) = frame.cursor.unwrap();
            assert_eq!(frame.lines.len(), height);
            assert_eq!(plain(&frame.lines[row]).trim(), "界here", "{text}");
            assert_eq!(col, layout::gutter(width) + "界".width(), "{text}");
            if height >= 2 {
                assert_eq!(text.matches("OAuth callback").count(), 1, "{text}");
                assert!(text.contains("devbox"), "{text}");
            }
            if height <= 2 {
                assert!(
                    !text.contains("My reply") && !text.contains("Book"),
                    "{text}"
                );
            }
            if height == 18 {
                let mut rows = text.lines();
                for label in ["Book", "My reply", "Ctrl+G editor", "界here", "F5 draft"] {
                    assert!(rows.any(|r| r.contains(label)), "{label} in {text}");
                }
                assert!(!text.contains("Enter send"), "{text}");
            }
        }
    }
}

#[test]
fn individual_composer_controls_follow_the_current_host_actions() {
    use thread::ComposerRow;
    let summary = callback(Status::Parked);
    let mut view = ThreadView::default();
    view.draft = Some("text".into());
    view.draft_caret = Some(0);
    view.composer.vim = true;
    view.composer.rows = vec![
        ComposerRow::Editor,
        ComposerRow::Control("provider"),
        ComposerRow::Control("send"),
        ComposerRow::Control("close"),
    ];
    let render = |v: &ThreadView| {
        plain(
            &v.render(&summary, &[], 48, 16, Theme::default(), &[])
                .lines
                .join("\n"),
        )
    };
    view.mode = Some("INSERT");
    let insert = render(&view);
    assert!(
        insert.contains("INSERT") && insert.contains("Enter newline"),
        "{insert}"
    );
    for unavailable in ["Enter send", "Esc keep", "F2 provider"] {
        assert!(!insert.contains(unavailable), "{insert}");
    }
    view.mode = Some("NORMAL");
    view.can_configure = true;
    let normal = render(&view);
    for action in ["NORMAL", "Enter send", "Esc keep", "F2 provider"] {
        assert_eq!(normal.matches(action).count(), 1, "{action} in {normal}");
    }
}
