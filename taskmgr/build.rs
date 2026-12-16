fn main() {
    println!("cargo:rerun-if-changed=releases.json");
    let data: serde_json::Value =
        serde_json::from_str(include_str!("releases.json")).expect("Invalid offline changelog");
    let entries = data.as_array().expect("Expected a release list");
    assert!(entries.len() >= 4);
    assert_eq!(
        entries[0][0],
        env!("CARGO_PKG_VERSION"),
        "Add the release first in releases.json"
    );
    for entry in entries.iter().take(4) {
        assert!(entry[1].as_str().is_some_and(|d| d.len() == 10));
        let changes = entry[2].as_array().expect("Missing changes");
        assert!(!changes.is_empty());
        for change in changes {
            assert!(matches!(
                change[0].as_str(),
                Some("New" | "Improved" | "Fixed" | "Removed")
            ));
            assert!(change[1].as_str().is_some_and(|v| !v.is_empty()));
        }
    }
}
