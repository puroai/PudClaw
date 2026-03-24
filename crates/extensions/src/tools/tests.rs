use provider::Tool;

use super::{tools_library_summary, ExecTool, ExecRuntime};

#[test]
fn library_summary_describes_tools_goal() {
    let summary = tools_library_summary();

    assert_eq!(summary.name, "opencompany-extensions-tools");
    assert!(summary.purpose.contains("provider-compatible"));
    assert!(summary.purpose.contains("runtime"));
}

#[test]
fn extension_tools_expose_openai_parameters_schema() {
    let runtime = ExecRuntime::new(std::env::temp_dir()).expect("temp dir exists");
    let def = ExecTool::from_runtime(runtime).definition();
    let params = def.parameters.expect("exec tool should declare parameters schema");
    assert_eq!(params["type"], "object");
    assert!(params["properties"]["command"].is_object());
    assert!(params["required"].as_array().is_some());
}
