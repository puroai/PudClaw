use super::library_summary;

#[test]
fn library_summary_describes_tools_goal() {
    let summary = library_summary();

    assert_eq!(summary.name, "opencompany-tools");
    assert!(summary.purpose.contains("Compatibility shim"));
    assert!(summary.purpose.contains("opencompany-extensions"));
}
