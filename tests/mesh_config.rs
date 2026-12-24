//! Validate public mesh settings without needing a running daemon.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use serde_json::{Value, json};
use uuid::Uuid;

fn link(host: &str, port: u16) -> Value {
    json!({"host":host,"id":Uuid::new_v4(),"address":format!("127.0.0.1:{port}"),"grant_file":"absent.json"})
}

#[test]
fn mesh_is_optional_and_grant_management_needs_no_live_link() {
    let orb = Orb::new();
    let mut cfg = hosts::config(&orb);
    cfg["mesh"] = json!({"id":Uuid::new_v4(),"links":[link("relay", 45101)]});
    hosts::save(&orb, cfg);
    assert_eq!(orb.run(&["integration", "list"]), json!([]));
    let grant = orb.run(&[
        "integration",
        "grant",
        "view",
        "--scope",
        "orb",
        "--preset",
        "custom",
        "--allow",
        "routes.read",
    ]);
    assert_eq!(
        grant["operations"],
        json!(["capabilities.read", "routes.read"])
    );
    orb.run(&["integration", "revoke", "view"]);
}

#[test]
fn mesh_validation_rejects_bad_edges_and_duplicate_identities() {
    let orb = Orb::new();
    let mut cfg = hosts::config(&orb);
    let id = Uuid::new_v4();
    let child =
        json!({"host":"legacy","token":"child-host-test-token","address":"127.0.0.1:45000"});
    cfg["children"] = json!([child]);
    let first = link("relay", 45101);
    let invalid = |mesh: Value| {
        let mut candidate = cfg.clone();
        candidate["mesh"] = mesh;
        hosts::save(&orb, candidate);
        let output = orb
            .command()
            .args(["integration", "list"])
            .output()
            .unwrap();
        assert!(
            !output.status.success() && output.stdout.is_empty(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(!String::from_utf8_lossy(&output.stderr).contains("PRIVATE"));
    };
    invalid(json!({"id":Uuid::nil()}));
    invalid(json!({"id":id,"extra":true}));
    for (field, value) in [
        ("host", json!("devbox")),
        ("host", json!("bad/name")),
        ("host", json!("legacy")),
        ("id", json!(id)),
        ("id", json!(Uuid::nil())),
        ("address", cfg["listen"].clone()),
        ("address", child["address"].clone()),
        ("address", json!("192.0.2.1:45101")),
        ("address", json!("[::1]:0")),
        ("grant_file", json!("")),
        ("token", json!("PRIVATE")),
    ] {
        let mut bad = first.clone();
        bad[field] = value;
        invalid(json!({"id":id,"links":[bad]}));
    }
    for field in ["host", "id", "address"] {
        let mut other = link("other", 45102);
        other[field] = first[field].clone();
        invalid(json!({"id":id,"links":[first,other]}));
    }
    let links: Vec<_> = (0..33)
        .map(|i| link(&format!("host-{i}"), 45100 + i))
        .collect();
    invalid(json!({"id":id,"links":links}));
    cfg["mesh"] = json!({"id":id,"links":&links[..32]});
    hosts::save(&orb, cfg);
    assert_eq!(orb.run(&["integration", "list"]), json!([]));
}
