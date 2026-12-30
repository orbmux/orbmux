use super::*;

fn node(host: &str) -> Node {
    Node::new(host, Uuid::new_v4())
}

fn row(thread: &str) -> Thread {
    Thread {
        thread: thread.into(),
        // The session owner can differ from the execution host.
        session: "owner/main".into(),
        thread_name: "Review".into(),
        status: "parked".into(),
        provider: None,
        pending_request: None,
        online: true,
    }
}

fn destination(path: &[&Node]) -> Destination {
    Destination {
        path: path.iter().map(|&n| n.clone()).collect(),
        rows: vec![],
    }
}

fn advertisement(source: &Node, destinations: Vec<Destination>) -> Advertisement {
    Advertisement {
        source: source.clone(),
        destinations,
    }
}

#[test]
fn reciprocal_paths_and_exhausted_hops_do_not_hide_other_destinations() {
    let local = node("local");
    let relay = node("relay");
    let mut furthest = destination(&[&relay]);
    for i in 1..MAX_HOPS {
        furthest.path.push(node(&format!("host-{i}")));
    }
    let mut exhausted = furthest.clone();
    exhausted.path.push(node("farther"));
    let mut leaf = destination(&[&relay, &node("leaf")]);
    leaf.rows.push(row("leaf/task"));
    let ad = advertisement(
        &relay,
        vec![
            destination(&[&relay, &local]),
            destination(&[&relay, &local, &node("behind")]),
            leaf,
            furthest,
            exhausted.clone(),
        ],
    );
    let routes = ad.validate(&local, &relay).unwrap();
    assert_eq!(routes.len(), 2);
    assert_eq!(routes[0].path[..2], [local.clone(), relay.clone()]);
    assert_eq!(routes[0].rows[0].thread, "leaf/task");
    assert_eq!(routes[1].path.len(), MAX_HOPS + 1);
    assert_eq!(
        routes[1].path.last().unwrap().host,
        format!("host-{}", MAX_HOPS - 1)
    );

    // A neighbor could legitimately use its final hop, but never more.
    exhausted.path.push(node("too-far"));
    assert!(
        advertisement(&relay, vec![exhausted])
            .validate(&local, &relay)
            .is_err()
    );
}

#[test]
fn a_bad_source_path_or_identity_rejects_the_whole_advertisement() {
    let local = node("local");
    let relay = node("relay");
    let valid = destination(&[&relay, &node("leaf")]);
    assert!(
        advertisement(&node("relay"), vec![valid.clone()])
            .validate(&local, &relay)
            .is_err()
    );
    for path in [
        destination(&[]),
        destination(&[&node("relay")]),
        destination(&[&relay, &node("bad/name")]),
        destination(&[&relay, &Node::new("empty", Uuid::nil())]),
        destination(&[&relay, &relay]),
        destination(&[&relay, &node("relay")]),
        destination(&[&relay, &Node::new("alias", relay.id)]),
        valid.clone(),
    ] {
        let ad = advertisement(&relay, vec![valid.clone(), path.clone()]);
        assert!(ad.validate(&local, &relay).is_err(), "{:?}", path.path);
    }
}

#[test]
fn only_distinct_online_rows_owned_by_the_destination_are_advertised() {
    let local = node("local");
    let relay = node("relay");
    let good = row("leaf/task");
    for rows in [
        vec![row("relay/task")],
        vec![row("leaf/")],
        vec![good.clone(), good.clone()],
        vec![Thread {
            session: "missing-host".into(),
            ..good.clone()
        }],
        vec![Thread {
            online: false,
            ..good.clone()
        }],
        vec![Thread {
            pending_request: Some("private request body".into()),
            ..good.clone()
        }],
        vec![Thread {
            status: String::new(),
            ..good.clone()
        }],
    ] {
        let mut leaf = destination(&[&relay, &node("leaf")]);
        leaf.rows = rows;
        assert!(
            advertisement(&relay, vec![leaf])
                .validate(&local, &relay)
                .is_err()
        );
    }
}

fn candidate(path: &[&Node]) -> Candidate {
    Candidate {
        destination: destination(path),
        online: true,
    }
}

#[test]
fn local_configured_and_discovered_identities_must_agree_across_all_paths() {
    let local = node("local");
    let relay = node("relay");
    let first = node("first");
    let second = node("second");
    let leaf = node("leaf");
    let links = [Link {
        host: relay.host.clone(),
        id: relay.id,
        address: "127.0.0.1:8800".parse().unwrap(),
        grant_file: "unused".into(),
    }];
    let known = candidate(&[&local, &first, &leaf]);
    for conflict in [&local, &relay, &first, &leaf] {
        for impostor in [node(&conflict.host), Node::new("alias", conflict.id)] {
            let other = candidate(&[&local, &second, &impostor, &node("another")]);
            assert!(
                Table::build(&local, &links, [known.clone(), other].into_iter()).is_none(),
                "conflict with {conflict:?} via {impostor:?}"
            );
        }
    }
}

#[test]
fn ranking_prefers_online_then_shortest_then_lexical_and_never_combines_grants() {
    let local = node("local");
    let alpha = node("alpha");
    let beta = node("beta");
    let dev = node("dev");
    let mut offline = candidate(&[&local, &dev]);
    offline.online = false;
    let longer = candidate(&[&local, &node("a"), &alpha, &dev]);
    let mut other = candidate(&[&local, &beta, &dev]);
    other.destination.rows.push(row("dev/other"));
    let mut selected = candidate(&[&local, &alpha, &dev]);
    for allowed in [false, true] {
        if allowed {
            selected.destination.rows.push(row("dev/selected"));
        }
        let candidates = [
            offline.clone(),
            longer.clone(),
            other.clone(),
            selected.clone(),
        ];
        let table = Table::build(&local, &[], candidates.into_iter()).unwrap();
        assert_eq!(
            table.routes.keys().map(String::as_str).collect::<Vec<_>>(),
            ["dev"]
        );
        let paths = &table.routes["dev"];
        assert_eq!(paths.len(), 4);
        for (actual, expected) in paths.iter().zip([&selected, &other, &longer, &offline]) {
            assert_eq!(actual.destination.path, expected.destination.path);
        }
        let visible: Vec<_> = table.rows().map(|r| r.thread.as_str()).collect();
        assert_eq!(
            visible,
            if allowed {
                vec!["dev/selected"]
            } else {
                vec![]
            }
        );
    }
}

#[test]
fn decode_only_one_v1_payload_and_discard_diagnostics() {
    let validate = payload::<Node>;
    let local = node("local");
    let encode = |v| serde_json::to_vec(&v).unwrap();
    let failure = serde_json::json!({"code":"ambiguous_host","message":"PRIVATE"});
    for invalid in [
        serde_json::json!({"version":2,"data":local}),
        serde_json::json!({"version":1,"data":local,"error":failure}),
        serde_json::json!({"version":1,"data":local,"error":null}),
        serde_json::json!({"version":1}),
    ] {
        assert_eq!(validate(&encode(invalid)), Err(ReadError::Invalid));
    }
    assert_eq!(
        validate(&encode(serde_json::json!({"version":1,"error":failure}))),
        Err(ReadError::Rejected("ambiguous_host".into()))
    );
    assert_eq!(
        validate(&encode(
            serde_json::json!({"version":1,"data":local,"extra":true})
        )),
        Ok(local)
    );
}
