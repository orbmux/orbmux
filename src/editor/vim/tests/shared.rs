use super::*;

fn keys(doc: &mut Document, id: u64, keys: &str) {
    for k in keys.chars() {
        doc.input(
            id,
            if k == '\x1b' {
                Key::Escape
            } else {
                Key::Char(k)
            },
        )
        .unwrap();
    }
}

#[test]
fn counted_history_keeps_a_peer_between_disjoint_edits_on_its_text() {
    let mut doc = Document::new("one\nmiddle\nlast".into());
    let a = doc.open();
    let b = doc.open();
    keys(&mut doc, b, "jllvl");
    let selection = |doc: &Document| doc.view(b).selection(doc.buffer()).unwrap().unwrap();
    let original = selection(&doc);
    keys(&mut doc, a, "xG0x");
    assert_eq!(doc.buffer().text(), "ne\nmiddle\nast");
    assert_eq!(selection(&doc), original);
    keys(&mut doc, a, "2u");
    assert_eq!(doc.buffer().text(), "one\nmiddle\nlast");
    assert_eq!(selection(&doc), original);
    keys(&mut doc, a, "2");
    doc.input(a, Key::CtrlR).unwrap();
    assert_eq!(selection(&doc), original);
}

#[test]
fn a_peer_keeps_its_vertical_goal_during_an_unrelated_edit() {
    let mut doc = Document::new("abcdef\nx\nabcdef\nend".into());
    let a = doc.open();
    let b = doc.open();
    keys(&mut doc, b, "5lj");
    keys(&mut doc, a, "GA!\x1b");
    keys(&mut doc, b, "j");
    assert_eq!(doc.view(b).caret().position, Caret::at(2, 5).position);
}

#[test]
fn shared_change_rebases_both_visual_endpoints_and_the_insert_boundary() {
    let mut doc = Document::new("one\n界👩‍💻q\nthree".into());
    let a = doc.open();
    let b = doc.open();
    let c = doc.open();
    keys(&mut doc, b, "jlvj");
    keys(&mut doc, c, "jli");
    let selection = |doc: &Document| doc.view(b).selection(doc.buffer()).unwrap().unwrap();
    let old = selection(&doc);
    doc.input(a, Key::Paste("👋\n")).unwrap();
    let shifted = selection(&doc);
    assert_eq!(shifted.start.line, old.start.line + 1);
    assert_eq!(shifted.end.line, old.end.line + 1);
    assert_eq!(doc.view(c).caret(), Caret::at(2, 1));
    assert_eq!(doc.view(c).mode(), Mode::Insert);
    keys(&mut doc, a, "u");
    assert_eq!(selection(&doc), old);
    assert_eq!(doc.view(c).caret(), Caret::at(1, 1));
    keys(&mut doc, c, "é\x1b");
    assert_eq!(doc.buffer().text(), "one\n界é👩‍💻q\nthree");
    assert_eq!(selection(&doc).start, Caret::at(1, 2).position);
}

#[test]
fn a_mapping_is_one_shared_step_and_a_late_result_is_rejected() {
    let mut doc = Document::new("a\nmiddle\nz".into());
    let a = doc.open();
    let b = doc.open();
    let c = doc.open();
    keys(&mut doc, a, "j");
    keys(&mut doc, b, "jlli");
    doc.replace_line(a, 0, "x\r\n👩‍💻").unwrap();
    assert_eq!(doc.buffer().text(), "a\nx\n👩‍💻\nz");
    assert_eq!(doc.view(b).caret(), Caret::at(2, 1));
    assert_eq!(doc.view(c).caret(), Caret::at(0, 0));
    assert!(doc.replace_line(a, 0, "stale").is_err());
    keys(&mut doc, c, "u");
    assert_eq!(doc.buffer().text(), "a\nmiddle\nz");
    doc.input(c, Key::CtrlR).unwrap();
    assert_eq!(doc.buffer().text(), "a\nx\n👩‍💻\nz");
    assert_eq!(doc.view(b).caret(), Caret::at(2, 1));
}

#[test]
fn insertion_that_joins_clusters_snaps_peer_positions_and_interrupts_insert_grouping() {
    let mut doc = Document::new("a👩💻".into());
    let a = doc.open();
    let b = doc.open();
    keys(&mut doc, a, "lli");
    keys(&mut doc, b, "lli");
    keys(&mut doc, a, "\u{200d}");
    assert_eq!(doc.view(b).caret(), Caret::at(0, 2));
    keys(&mut doc, b, "B");
    keys(&mut doc, a, "A\x1bu");
    assert_eq!(doc.buffer().text(), "a👩‍💻B");
    keys(&mut doc, a, "u");
    assert_eq!(doc.buffer().text(), "a👩‍💻");
    keys(&mut doc, a, "u");
    assert_eq!(doc.buffer().text(), "a👩💻");
}
