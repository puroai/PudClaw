use super::library_summary;

#[test]
fn library_summary_describes_extensions_goal() {
    let summary = library_summary();

    assert_eq!(summary.name, "opencompany-extensions");
    assert!(summary.purpose.contains("session storage"));
    assert!(summary.purpose.contains("event bus"));
    assert!(summary.purpose.contains("tool"));
}
