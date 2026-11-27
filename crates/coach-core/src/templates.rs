// Local prompt template library. Stored under the plugin data directory only;
// nothing here touches ZCode's own history.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MAX_TEMPLATES: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub uses: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateInput {
    pub id: Option<String>,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub source: String,
}

pub fn store(data_dir: &Path) -> PathBuf {
    data_dir.join("templates.json")
}

fn read(path: &Path) -> Vec<Template> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write(path: &Path, list: &[Template]) -> Result<(), String> {
    let dir = path.parent().ok_or("storage_error")?;
    fs::create_dir_all(dir).map_err(|_| "storage_error")?;
    let text = serde_json::to_string_pretty(list).map_err(|_| "storage_error")?;
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, text).map_err(|_| "storage_error")?;
    fs::rename(&temp, path).map_err(|_| "storage_error".to_string())
}

fn clean_text(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag = clean_text(tag, 24).replace(['\n', '\t', ','], " ");
        let tag = tag.trim().to_owned();
        if !tag.is_empty() && !out.contains(&tag) && out.len() < 8 {
            out.push(tag);
        }
    }
    out
}

fn upsert(list: &mut Vec<Template>, input: TemplateInput, now: i64) -> Result<Template, String> {
    let title = clean_text(&input.title, 80);
    let body = clean_text(&input.body, 8000);
    if title.is_empty() || body.is_empty() {
        return Err("invalid_template".into());
    }
    let tags = clean_tags(&input.tags);
    let source = clean_text(&input.source, 40);
    if let Some(id) = input.id.as_deref().filter(|id| !id.is_empty()) {
        let existing = list
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or("template_missing")?;
        existing.title = title;
        existing.body = body;
        existing.tags = tags;
        existing.updated_at = now;
        return Ok(existing.clone());
    }
    if list.len() >= MAX_TEMPLATES {
        return Err("template_limit".into());
    }
    let mut hash = Sha256::new();
    hash.update(&title);
    hash.update(&body);
    hash.update(now.to_le_bytes());
    hash.update((list.len() as u64).to_le_bytes());
    let template = Template {
        id: format!("{:x}", hash.finalize())[..16].to_owned(),
        title,
        body,
        tags,
        source,
        created_at: now,
        updated_at: now,
        uses: 0,
    };
    list.insert(0, template.clone());
    Ok(template)
}

/// Markdown export: one `## title` block per template, tags on a `标签：` line.
fn to_markdown(list: &[Template]) -> String {
    let mut out = String::from("# 提示词模板\n\n");
    for template in list {
        out.push_str(&format!("## {}\n\n", template.title.replace('\n', " ")));
        if !template.tags.is_empty() {
            out.push_str(&format!("标签：{}\n\n", template.tags.join("、")));
        }
        out.push_str("```text\n");
        out.push_str(&template.body.replace("```", "ˋˋˋ"));
        out.push_str("\n```\n\n");
    }
    out
}

fn from_markdown(text: &str) -> Vec<TemplateInput> {
    let mut out = Vec::new();
    for block in text.split("\n## ").skip(1) {
        let (title, rest) = block.split_once('\n').unwrap_or((block, ""));
        let tags = rest
            .lines()
            .find_map(|line| line.trim().strip_prefix("标签："))
            .map(|line| {
                line.split(['、', ',', '，'])
                    .map(|t| t.trim().to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let body = match (rest.find("```"), rest.rfind("```")) {
            (Some(start), Some(end)) if end > start => {
                let inner = &rest[start + 3..end];
                inner
                    .split_once('\n')
                    .map(|(_, b)| b)
                    .unwrap_or(inner)
                    .trim_end()
                    .to_owned()
            }
            _ => rest
                .lines()
                .filter(|l| !l.trim().starts_with("标签："))
                .collect::<Vec<_>>()
                .join("\n"),
        };
        out.push(TemplateInput {
            id: None,
            title: title.trim().to_owned(),
            body,
            tags,
            source: "导入".into(),
        });
    }
    out
}

pub fn list(data_dir: &Path) -> Result<Vec<Template>, String> {
    Ok(read(&store(data_dir)))
}

pub fn save(data_dir: &Path, template: TemplateInput, now: i64) -> Result<Template, String> {
    let path = store(data_dir);
    let mut list = read(&path);
    let saved = upsert(&mut list, template, now)?;
    write(&path, &list)?;
    Ok(saved)
}

pub fn delete(data_dir: &Path, id: &str) -> Result<(), String> {
    let path = store(data_dir);
    let mut list = read(&path);
    list.retain(|t| t.id != id);
    write(&path, &list)
}

pub fn mark_used(data_dir: &Path, id: &str) -> Result<(), String> {
    let path = store(data_dir);
    let mut list = read(&path);
    if let Some(template) = list.iter_mut().find(|t| t.id == id) {
        template.uses = template.uses.saturating_add(1);
    }
    write(&path, &list)
}

pub fn export(data_dir: &Path) -> Result<String, String> {
    Ok(to_markdown(&read(&store(data_dir))))
}

pub fn import(data_dir: &Path, markdown: &str, now: i64) -> Result<u32, String> {
    if markdown.len() > 2_000_000 {
        return Err("invalid_template".into());
    }
    let path = store(data_dir);
    let mut list = read(&path);
    let mut added = 0;
    for input in from_markdown(markdown) {
        if list
            .iter()
            .any(|t| t.title == input.title.trim() && t.body.trim() == input.body.trim())
        {
            continue;
        }
        if upsert(&mut list, input, now + i64::from(added)).is_ok() {
            added += 1;
        }
    }
    write(&path, &list)?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(title: &str, body: &str) -> TemplateInput {
        TemplateInput {
            id: None,
            title: title.into(),
            body: body.into(),
            tags: vec!["修复".into(), "修复".into()],
            source: "AI 点评".into(),
        }
    }

    #[test]
    fn create_update_delete_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("templates.json");
        let mut list = Vec::new();
        let created = upsert(
            &mut list,
            input("修 bug", "目标：{问题}\n验收：测试通过"),
            1,
        )
        .unwrap();
        assert_eq!(created.tags, ["修复"]);
        let mut edit = input("修复 bug", "新正文");
        edit.id = Some(created.id.clone());
        let updated = upsert(&mut list, edit, 2).unwrap();
        assert_eq!(
            (
                updated.title.as_str(),
                updated.created_at,
                updated.updated_at
            ),
            ("修复 bug", 1, 2)
        );
        assert_eq!(
            upsert(&mut list, input(" ", "x"), 3).unwrap_err(),
            "invalid_template"
        );
        write(&path, &list).unwrap();
        assert_eq!(read(&path), list);
        list.retain(|t| t.id != created.id);
        assert!(list.is_empty());
    }

    #[test]
    fn markdown_round_trip_keeps_titles_tags_and_body() {
        let mut list = Vec::new();
        upsert(&mut list, input("开场模板", "目标：\n- 一\n- 二"), 1).unwrap();
        upsert(&mut list, input("审查", "改完运行 npm test"), 2).unwrap();
        let parsed = from_markdown(&to_markdown(&list));
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1].title, "开场模板");
        assert_eq!(parsed[1].body, "目标：\n- 一\n- 二");
        assert_eq!(parsed[1].tags, ["修复"]);
    }

    #[test]
    fn public_api_persists_to_data_dir() {
        let dir = tempfile::tempdir().unwrap();
        let saved = save(dir.path(), input("导入", "正文"), 10).unwrap();
        assert_eq!(list(dir.path()).unwrap().len(), 1);
        mark_used(dir.path(), &saved.id).unwrap();
        assert_eq!(list(dir.path()).unwrap()[0].uses, 1);
        let text = export(dir.path()).unwrap();
        assert!(text.contains("## 导入"));
        assert_eq!(import(dir.path(), &text, 20).unwrap(), 0);
        delete(dir.path(), &saved.id).unwrap();
        assert!(list(dir.path()).unwrap().is_empty());
    }
}
