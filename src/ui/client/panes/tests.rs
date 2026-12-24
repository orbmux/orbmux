use super::*;
use crate::plugins::config::{Dashboard, Layout, LayoutKind, LayoutNode};

fn config() -> Config {
    serde_json::from_str(
        r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
    )
    .unwrap()
}

fn window() -> ClientWindow {
    ClientWindow::new(&config(), Default::default(), None, None, false)
}

fn leaf(name: &str, size: Option<usize>) -> LayoutNode {
    LayoutNode {
        size,
        kind: LayoutKind::Window {
            name: name.into(),
            dashboard: Dashboard {
                plugin: "board.lua".into(),
                view: "home".into(),
            },
        },
    }
}

fn group(kind: LayoutKind) -> LayoutNode {
    LayoutNode { size: None, kind }
}

fn install(root: LayoutNode, focus: &str) -> Panes {
    let layout = Layout {
        root,
        focus: focus.into(),
        keys: Default::default(),
    };
    let mut panes = Panes::new(window());
    let windows = layout.windows().iter().map(|_| window()).collect();
    panes.install(&layout, windows);
    panes
}

fn nested() -> Panes {
    install(
        group(LayoutKind::Columns(vec![
            leaf("files", Some(32)),
            group(LayoutKind::Rows(vec![
                leaf("reader", None),
                leaf("log", Some(10)),
            ])),
            leaf("activity", None),
        ])),
        "log",
    )
}

#[test]
fn lua_sees_only_drawn_window_bodies_in_the_active_layout() {
    let mut panes = nested();
    let area = Rect::new(115, 32);
    let windows = panes.visible_windows(area);
    assert_eq!(windows.len(), 4);
    assert_eq!(windows.iter().filter(|w| w.focused).count(), 1);
    let focused = &windows[2];
    assert!(focused.focused);
    assert_eq!(focused.name.as_deref(), Some("log"));
    assert_eq!((focused.width, focused.height), (41, 9));
    for small in [Rect::new(4, 3), Rect::new(8, 1)] {
        let windows = panes.visible_windows(small);
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].id, focused.id);
    }
    assert!(panes.visible_windows(Rect::new(0, 0)).is_empty());
    panes.zoom = true;
    let zoomed = panes.visible_windows(area);
    assert_eq!(zoomed.len(), 1);
    assert_eq!(zoomed[0].id, focused.id);
    assert_eq!((zoomed[0].width, zoomed[0].height), (115, 31));
}

#[test]
fn fixed_cells_then_equal_shares_in_declaration_order() {
    let mut panes = nested();
    let area = Rect::new(115, 32);
    assert_eq!(panes.focus, 2);
    assert_eq!(
        panes.rects(area),
        vec![
            Rect::new(32, 32),
            Rect {
                x: 32,
                y: 0,
                w: 42,
                h: 22
            },
            Rect {
                x: 32,
                y: 22,
                w: 42,
                h: 10
            },
            Rect {
                x: 74,
                y: 0,
                w: 41,
                h: 32
            },
        ]
    );
    panes.command(Key::Up, area);
    assert_eq!(panes.focus, 1);
    panes.command(Key::Right, area);
    assert_eq!(panes.focus, 3);
    panes.focus_named("files").unwrap();
    assert!(panes.focus_named("missing").is_err());
    assert_eq!(panes.focus, 0);
    assert!(panes.resize(Axis::Rows, 1, area).is_err());
}

#[test]
fn nested_flexible_groups_reserve_their_minimum_before_rounding() {
    let panes = install(
        group(LayoutKind::Rows(vec![
            leaf("one", None),
            group(LayoutKind::Rows(vec![
                leaf("two", None),
                leaf("three", Some(13)),
            ])),
            leaf("four", None),
        ])),
        "one",
    );
    let area = Rect::new(25, 41);
    assert!(panes.root.fits(area));
    let heights: Vec<_> = panes.rects(area).iter().map(|r| r.h).collect();
    assert_eq!(heights, [10, 9, 13, 9]);
    assert!(panes.root.fits(Rect::new(25, 40)));
    assert!(!panes.root.fits(Rect::new(25, 39)));
    assert!(!panes.root.fits(Rect::new(24, 41)));
}

#[test]
fn resize_zoom_and_narrow_fallback_preserve_dimensions_and_state() {
    let mut panes = nested();
    let area = Rect::new(115, 32);
    let id = panes.active().plug.id;
    panes.active().sessions.selected = "devbox/selected".into();
    panes.resize(Axis::Columns, 5, area).unwrap();
    panes.resize(Axis::Rows, 3, area).unwrap();
    let rects = panes.rects(area);
    assert_eq!(
        rects[2],
        Rect {
            x: 32,
            y: 19,
            w: 47,
            h: 13
        }
    );
    assert_eq!(
        rects[3],
        Rect {
            x: 79,
            y: 0,
            w: 36,
            h: 32
        }
    );
    panes.command(Key::Char('z'), area);
    assert!(panes.zoom);
    for small in [
        Rect::new(0, 0),
        Rect::new(1, 1),
        Rect::new(103, 32),
        Rect::new(115, 21),
    ] {
        assert!(!panes.root.fits(small));
        assert!(panes.resize(Axis::Columns, -1, small).is_err());
    }
    panes.command(Key::Char('z'), area);
    assert!(!panes.zoom);
    assert_eq!(panes.rects(area), rects);
    assert_eq!(panes.active().plug.id, id);
    assert_eq!(panes.active().sessions.selected, "devbox/selected");
    assert_eq!(panes.rects(Rect::new(135, 32))[2], rects[2]);
}

#[test]
fn resize_moves_the_nearest_matching_divider_and_respects_both_minima() {
    let mut panes = install(
        group(LayoutKind::Columns(vec![
            leaf("one", None),
            group(LayoutKind::Columns(vec![
                leaf("two", None),
                leaf("three", None),
            ])),
        ])),
        "two",
    );
    let area = Rect::new(180, 20);
    panes.resize(Axis::Columns, 500, area).unwrap();
    let widths = |panes: &Panes| panes.rects(area).iter().map(|r| r.w).collect::<Vec<_>>();
    assert_eq!(widths(&panes), [90, 65, 25]);
    panes.resize(Axis::Columns, -500, area).unwrap();
    assert_eq!(widths(&panes), [90, 25, 65]);
    panes.focus_named("one").unwrap();
    panes.resize(Axis::Columns, 500, area).unwrap();
    assert_eq!(widths(&panes), [130, 25, 25]);
}

#[tokio::test]
async fn closing_a_sibling_keeps_a_pending_window_and_zoom_by_identity() {
    let mut panes = nested();
    let config = config();
    let api = Api::new(&config).unwrap();
    let area = Rect::new(115, 32);
    let live = panes.active().plug.id;
    // Both refreshes are queued on this thread until we yield.
    panes.active().poll_refresh(&api, &config, true).await;
    panes.focus_named("reader").unwrap();
    let removed = panes.active().plug.id;
    panes.active().poll_refresh(&api, &config, true).await;
    panes.command(Key::Char('z'), area);
    panes.close();
    assert!(panes.zoom);
    assert!(panes.items.iter().all(|p| p.app.plug.id != removed));
    assert_eq!(panes.active().plug.id, live);
    assert!(panes.active().pending.is_some());
    assert_eq!(
        panes.rects(area)[1],
        Rect {
            x: 32,
            y: 0,
            w: 42,
            h: 32
        }
    );
    assert!(panes.focus_named("reader").is_err());
    panes.close();
    panes.close();
    assert!(!panes.zoom);
    assert_eq!(panes.items.len(), 1);
    assert_eq!(panes.rects(area), [area]);
}

#[test]
fn temporary_split_returns_to_the_named_origin_and_its_previous_size() {
    let mut panes = nested();
    let area = Rect::new(180, 32);
    panes.focus_named("files").unwrap();
    panes.resize(Axis::Columns, 5, area).unwrap();
    let before = panes.rects(area);
    let origin_id = panes.active().plug.id;
    panes.command(Key::Char('z'), area);
    let origin = panes.insert_split(Axis::Rows, window());
    assert!(!panes.zoom);
    assert!(panes.items[panes.focus].name.is_none());
    panes.dismiss_split(origin);
    assert!(panes.zoom);
    assert_eq!(panes.active().plug.id, origin_id);
    assert_eq!(panes.rects(area), before);
}

#[test]
fn ordinary_splits_accept_resize_and_promote_a_sibling_subtree() {
    let mut panes = Panes::new(window());
    let area = Rect::new(120, 21);
    panes.insert_split(Axis::Columns, window());
    panes.resize(Axis::Columns, -5, area).unwrap();
    assert_eq!(panes.rects(area)[1].w, 55);
    panes.insert_split(Axis::Rows, window());
    panes.command(Key::Left, area);
    panes.close();
    assert_eq!(
        panes.rects(area),
        [
            Rect::new(120, 11),
            Rect {
                x: 0,
                y: 11,
                w: 120,
                h: 10
            }
        ]
    );
}

#[test]
fn closing_the_only_flexible_child_gives_its_space_to_the_next_sibling() {
    let mut panes = install(
        group(LayoutKind::Columns(vec![
            leaf("files", Some(32)),
            leaf("reader", None),
            leaf("activity", Some(30)),
        ])),
        "reader",
    );
    panes.close();
    assert_eq!(panes.items[panes.focus].name.as_deref(), Some("activity"));
    let rects = panes.rects(Rect::new(119, 18));
    assert_eq!((rects[0].w, rects[1].w), (32, 87));
}

#[tokio::test]
async fn tiny_frames_show_only_the_focus_and_still_accept_directional_movement() {
    let mut panes = nested();
    let config = config();
    let plugins = plug::Client::start(true, false).await.unwrap();
    let frame = |panes: &mut Panes, w, h| {
        let area = Rect::new(w, h);
        assert!(!panes.waiting_for_dashboard(area));
        let ((lines, _), _) = panes.frame(&config, area, Theme::default(), &plugins);
        lines.join("\n")
    };
    for (w, h) in [(0, 0), (1, 0), (0, 1), (1, 1), (1, 2)] {
        frame(&mut panes, w, h);
    }
    let small = frame(&mut panes, 40, 6);
    assert!(small.contains("▶ Pane 3 · log · small terminal"));
    assert!(!small.contains("files"));
    panes.command(Key::Left, Rect::new(40, 6));
    assert!(frame(&mut panes, 40, 6).contains("▶ Pane 1 · files"));
    let wide = frame(&mut panes, 115, 32);
    assert!(wide.contains("▶ Pane 1 · files"));
    assert!(wide.contains("Pane 3 · log"));
    assert!(!wide.contains("small terminal"));
}
