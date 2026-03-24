use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use provider::{Tool, Tools};
use serde_json::{json, Value};

use super::{EditFileTool, LocalTextTools, ReadFileTool, WriteFileTool};

#[test]
fn local_text_tools_register_all_file_tools() {
    let root = temp_workspace("definitions");
    let tools = LocalTextTools::new(&root).unwrap();
    let definitions = tools.definitions();

    assert_eq!(definitions.len(), 3);
    assert!(tools.get("read").is_some());
    assert!(tools.get("write").is_some());
    assert!(tools.get("edit").is_some());

    cleanup(&root);
}

#[test]
fn read_tool_returns_file_contents_as_json() {
    let root = temp_workspace("read");
    let file = root.join("notes.txt");
    fs::write(&file, "hello\nworld").unwrap();
    let tool = ReadFileTool::new(&root).unwrap();

    let response = tool
        .call(&json!({ "path": "notes.txt" }).to_string())
        .unwrap();
    let payload: Value = serde_json::from_str(&response).unwrap();

    assert_eq!(payload["path"], "notes.txt");
    assert_eq!(payload["content"], "hello\nworld");

    cleanup(&root);
}

#[test]
fn write_tool_creates_missing_parent_directories_when_requested() {
    let root = temp_workspace("write");
    let tool = WriteFileTool::new(&root).unwrap();

    let response = tool
        .call(
            &json!({
                "path": "nested/output.txt",
                "content": "created",
                "create_parents": true
            })
            .to_string(),
        )
        .unwrap();
    let payload: Value = serde_json::from_str(&response).unwrap();

    assert_eq!(payload["path"], "nested/output.txt");
    assert_eq!(
        fs::read_to_string(root.join("nested/output.txt")).unwrap(),
        "created"
    );

    cleanup(&root);
}

#[test]
fn edit_tool_replaces_unique_match() {
    let root = temp_workspace("edit");
    let file = root.join("draft.txt");
    fs::write(&file, "alpha beta gamma").unwrap();
    let tool = EditFileTool::new(&root).unwrap();

    let response = tool
        .call(
            &json!({
                "path": "draft.txt",
                "old_text": "beta",
                "new_text": "delta"
            })
            .to_string(),
        )
        .unwrap();
    let payload: Value = serde_json::from_str(&response).unwrap();

    assert_eq!(payload["replacements"], 1);
    assert_eq!(fs::read_to_string(file).unwrap(), "alpha delta gamma");

    cleanup(&root);
}

#[test]
fn edit_tool_rejects_ambiguous_replacements() {
    let root = temp_workspace("edit-ambiguous");
    let file = root.join("draft.txt");
    fs::write(&file, "same same").unwrap();
    let tool = EditFileTool::new(&root).unwrap();

    let error = tool
        .call(
            &json!({
                "path": "draft.txt",
                "old_text": "same",
                "new_text": "different"
            })
            .to_string(),
        )
        .unwrap_err();

    assert!(error.to_string().contains("set replace_all to true"));

    cleanup(&root);
}

#[test]
fn tools_reject_paths_outside_workspace_root() {
    let root = temp_workspace("escape");
    let tool = ReadFileTool::new(&root).unwrap();

    let error = tool
        .call(&json!({ "path": "../outside.txt" }).to_string())
        .unwrap_err();

    assert!(error.to_string().contains("escapes the workspace root"));

    cleanup(&root);
}

fn temp_workspace(label: &str) -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("opencompany-tools-{label}-{suffix}"));
    fs::create_dir_all(&root).unwrap();
    root
}

fn cleanup(root: &PathBuf) {
    let _ = fs::remove_dir_all(root);
}
