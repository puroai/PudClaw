use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{SkillError, SkillLoader};

#[test]
fn loader_rejects_missing_root_directory() {
    let root = std::env::temp_dir().join(format!("missing-skill-root-{}", unique_suffix()));
    let error = SkillLoader::new(&root).unwrap_err();

    match error {
        SkillError::RootNotFound(path) => assert_eq!(path, root),
        other => panic!("expected root not found error, got {other:?}"),
    }
}

#[test]
fn loader_rejects_root_path_that_is_a_file() {
    let root = temp_dir("root-file");
    let file = root.join("skills.txt");
    fs::write(&file, "not a directory").unwrap();

    let error = SkillLoader::new(&file).unwrap_err();

    match error {
        SkillError::RootIsNotDirectory(path) => assert_eq!(path, file),
        other => panic!("expected root is not directory error, got {other:?}"),
    }

    cleanup(&root);
}

#[test]
fn loader_scans_skill_directories_and_keeps_metadata() {
    let root = temp_dir("scan");
    let skill_dir = root.join("code-review");
    fs::create_dir_all(skill_dir.join("resources")).unwrap();
    fs::create_dir_all(skill_dir.join("scripts")).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        r#"---
name: code-review
description: Review code changes carefully
---

# Code Review

## Instructions
Review the diff.
"#,
    )
    .unwrap();
    fs::write(skill_dir.join("reference.md"), "Reference").unwrap();
    fs::write(skill_dir.join("LICENSE.txt"), "MIT").unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let skills = loader.load_all().unwrap();

    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "code-review");
    assert_eq!(skills[0].description, "Review code changes carefully");
    assert_eq!(skills[0].dir, skill_dir);
    assert!(skills[0].reference_file.is_some());
    assert!(skills[0].license_file.is_some());
    assert!(skills[0].resources_dir.is_some());
    assert!(skills[0].scripts_dir.is_some());

    cleanup(&root);
}

#[test]
fn loader_load_skill_dir_returns_header_and_body_content() {
    let root = temp_dir("single");
    let skill_dir = write_skill(
        &root,
        "doc-writer",
        r#"---
name: "doc-writer"
description: 'Create polished documentation'
---

# Doc Writer

## Instructions
Write the docs carefully.

## Examples
Show a concrete example.
"#,
    );

    let loader = SkillLoader::new(&root).unwrap();
    let skill = loader.load_skill_dir(&skill_dir).unwrap();

    assert_eq!(skill.header().name, "doc-writer");
    assert_eq!(skill.header().description, "Create polished documentation");
    assert!(skill.content.contains("# Doc Writer"));
    assert!(skill.content.contains("## Examples"));

    cleanup(&root);
}

#[test]
fn loader_ignores_directories_without_skill_file() {
    let root = temp_dir("ignore");
    fs::create_dir_all(root.join("not-a-skill")).unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let skills = loader.load_all().unwrap();

    assert!(skills.is_empty());

    cleanup(&root);
}

#[test]
fn loader_sorts_skills_by_name() {
    let root = temp_dir("sorted");
    write_skill(
        &root,
        "zebra",
        r#"---
name: zebra
description: Zebra skill
---

# Zebra
"#,
    );
    write_skill(
        &root,
        "alpha",
        r#"---
name: alpha
description: Alpha skill
---

# Alpha
"#,
    );

    let loader = SkillLoader::new(&root).unwrap();
    let skills = loader.load_all().unwrap();

    assert_eq!(
        skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "zebra"]
    );

    cleanup(&root);
}

#[test]
fn loader_errors_when_required_header_fields_are_missing() {
    let root = temp_dir("invalid");
    let skill_dir = root.join("broken");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        r#"---
name: broken
---

# Broken
"#,
    )
    .unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let error = loader.load_all().unwrap_err();

    match error {
        SkillError::InvalidSkillFrontMatter { message, .. } => {
            assert!(message.contains("description"));
        }
        other => panic!("expected invalid front matter error, got {other:?}"),
    }

    cleanup(&root);
}

#[test]
fn loader_errors_when_skill_file_is_missing_header_delimiters() {
    let root = temp_dir("missing-header-delimiters");
    let skill_dir = root.join("broken");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        r#"name: broken
description: Missing delimiters

# Broken
"#,
    )
    .unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let error = loader.load_skill_dir(&skill_dir).unwrap_err();

    match error {
        SkillError::InvalidSkillFrontMatter { message, .. } => {
            assert!(message.contains("expected `---` to start header"));
        }
        other => panic!("expected invalid front matter error, got {other:?}"),
    }

    cleanup(&root);
}

#[test]
fn loader_errors_when_header_is_not_closed() {
    let root = temp_dir("unclosed-header");
    let skill_dir = root.join("broken");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        r#"---
name: broken
description: Header not closed

# Broken
"#,
    )
    .unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let error = loader.load_skill_dir(&skill_dir).unwrap_err();

    match error {
        SkillError::InvalidSkillFrontMatter { message, .. } => {
            assert!(message.contains("closing `---`"));
        }
        other => panic!("expected invalid front matter error, got {other:?}"),
    }

    cleanup(&root);
}

#[test]
fn loader_errors_when_skill_content_is_empty() {
    let root = temp_dir("empty-content");
    let skill_dir = root.join("broken");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        r#"---
name: broken
description: Has no body
---
"#,
    )
    .unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let error = loader.load_skill_dir(&skill_dir).unwrap_err();

    match error {
        SkillError::InvalidSkillFrontMatter { message, .. } => {
            assert!(message.contains("content must not be empty"));
        }
        other => panic!("expected invalid front matter error, got {other:?}"),
    }

    cleanup(&root);
}

#[test]
fn loader_errors_when_loading_directory_without_skill_file() {
    let root = temp_dir("missing-skill-file");
    let skill_dir = root.join("missing");
    fs::create_dir_all(&skill_dir).unwrap();

    let loader = SkillLoader::new(&root).unwrap();
    let error = loader.load_skill_dir(&skill_dir).unwrap_err();

    match error {
        SkillError::MissingSkillFile(path) => assert_eq!(path, skill_dir),
        other => panic!("expected missing skill file error, got {other:?}"),
    }

    cleanup(&root);
}

fn temp_dir(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("opencompany-skill-{label}-{}", unique_suffix()));
    fs::create_dir_all(&root).unwrap();
    root
}

fn write_skill(root: &PathBuf, directory_name: &str, skill_markdown: &str) -> PathBuf {
    let skill_dir = root.join(directory_name);
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(skill_dir.join("SKILL.md"), skill_markdown).unwrap();
    skill_dir
}

fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

fn cleanup(root: &PathBuf) {
    let _ = fs::remove_dir_all(root);
}
