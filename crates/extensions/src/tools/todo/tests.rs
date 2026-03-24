use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use provider::Tool;
use serde_json::{json, Value};

use super::TodoTool;

#[test]
fn todo_tool_adds_lists_and_completes_items() {
    let root = temp_workspace("todo-basic");
    let tool = TodoTool::new(&root).unwrap();

    let created: Value = serde_json::from_str(
        &tool
            .call(
                &json!({
                    "action": "add",
                    "title": "Finish docs",
                    "details": "Update the architecture overview"
                })
                .to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    let todo_id = created["item"]["id"].as_str().unwrap().to_string();

    let listed: Value = serde_json::from_str(
        &tool
            .call(&json!({ "action": "list", "status": "open" }).to_string())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed["items"][0]["title"], "Finish docs");

    let completed: Value = serde_json::from_str(
        &tool
            .call(
                &json!({
                    "action": "complete",
                    "id": todo_id
                })
                .to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(completed["item"]["status"], "completed");

    cleanup(&root);
}

#[test]
fn todo_tool_updates_and_removes_items() {
    let root = temp_workspace("todo-update");
    let tool = TodoTool::new(&root).unwrap();

    let created: Value = serde_json::from_str(
        &tool
            .call(
                &json!({
                    "action": "add",
                    "title": "Initial"
                })
                .to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    let todo_id = created["item"]["id"].as_str().unwrap().to_string();

    let updated: Value = serde_json::from_str(
        &tool
            .call(
                &json!({
                    "action": "update",
                    "id": todo_id,
                    "title": "Updated title",
                    "tags": ["agent", "planning"]
                })
                .to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(updated["item"]["title"], "Updated title");
    assert_eq!(updated["item"]["tags"].as_array().unwrap().len(), 2);

    let removed: Value = serde_json::from_str(
        &tool
            .call(
                &json!({
                    "action": "remove",
                    "id": updated["item"]["id"]
                })
                .to_string(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(removed["kind"], "removed");

    cleanup(&root);
}

fn temp_workspace(label: &str) -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("opencompany-todo-{label}-{suffix}"));
    std::fs::create_dir_all(&root).unwrap();
    root
}

fn cleanup(root: &PathBuf) {
    let _ = std::fs::remove_dir_all(root);
}
