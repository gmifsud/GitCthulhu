//! The rules of `architecture_tests`, held against this workspace's own manifests.

#[test]
fn the_workspace_keeps_its_layers() {
    let broken = architecture_tests::check(&architecture_tests::load());
    let report: Vec<String> = broken.iter().map(ToString::to_string).collect();
    assert!(broken.is_empty(), "layering rules broken:\n{}", report.join("\n"));
}
