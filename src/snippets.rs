//! Native snippets manager data model, placeholders and import/export.
use crate::session;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FILE: &str = "snippets.json";

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Snippet {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub command: String,
    pub parameterized: bool,
    pub parameters: Vec<Parameter>,
    pub folder: String,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub pinned: bool,
    pub updated: u64,
    pub last_used: u64,
    pub use_count: u64,
}
impl Snippet {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 80
                && !self.name.chars().any(char::is_control),
            "Snippet name must be 1–80 visible characters"
        );
        ensure!(
            self.command.len() <= 65536 && !self.command.contains('\0'),
            "Snippet command must be at most 65536 bytes without NUL"
        );
        ensure!(
            self.description.chars().count() <= 500,
            "Description too long"
        );
        ensure!(
            !self.folder.chars().any(char::is_control) && self.folder.len() <= 200,
            "Invalid folder"
        );
        if self.parameterized {
            self.expand(&self.defaults(), false)?;
        }
        Ok(())
    }
    pub fn matches(&self, query: &str) -> bool {
        if query.trim().is_empty() {
            return true;
        }
        let q = query.to_lowercase();
        self.name.to_lowercase().contains(&q)
            || self.description.to_lowercase().contains(&q)
            || self.command.to_lowercase().contains(&q)
            || self.folder.to_lowercase().contains(&q)
            || self.tags.iter().any(|t| t.to_lowercase().contains(&q))
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Parameter {
    pub name: String,
    pub description: String,
    pub default: String,
    pub optional: bool,
}
impl Snippet {
    pub fn defaults(&self) -> BTreeMap<String, String> {
        self.parameters
            .iter()
            .map(|p| (p.name.clone(), p.default.clone()))
            .collect()
    }
    /// Single pass. Substitutions never become templates themselves.
    pub fn expand(&self, values: &BTreeMap<String, String>, required: bool) -> Result<String> {
        if !self.parameterized {
            return Ok(self.command.clone());
        }
        ensure!(self.parameters.len() <= 64, "At most 64 parameters");
        let mut names = std::collections::HashSet::new();
        for p in &self.parameters {
            ensure!(
                !p.name.is_empty()
                    && p.name.len() <= 64
                    && p.name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_'),
                "Use letters, digits and underscore for parameter names"
            );
            ensure!(names.insert(&p.name), "Duplicate parameter {}", p.name);
            ensure!(
                !required || p.optional || !values.get(&p.name).unwrap_or(&p.default).is_empty(),
                "{} is required",
                p.name
            );
        }
        let mut text = self.command.as_str();
        let mut out = String::new();
        while let Some(i) = text.find("@{") {
            if i > 0 && text.as_bytes()[i - 1] == b'@' {
                out.push_str(&text[..i - 1]);
                out.push_str("@{");
                text = &text[i + 2..];
                continue;
            }
            out.push_str(&text[..i]);
            let (name, rest) = text[i + 2..]
                .split_once('}')
                .context("Unclosed @{parameter}")?;
            let p = self
                .parameters
                .iter()
                .find(|p| p.name == name)
                .with_context(|| format!("Undeclared parameter {name}"))?;
            out.push_str(values.get(name).unwrap_or(&p.default));
            ensure!(out.len() <= 65536, "Expanded command exceeds 65536 bytes");
            text = rest;
        }
        out.push_str(text);
        ensure!(
            out.len() <= 65536 && !out.contains('\0'),
            "Invalid expanded command"
        );
        Ok(out)
    }
}
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in text.split(',').map(|s| s.trim().to_lowercase()) {
        if !t.is_empty() && !t.contains(char::is_control) && t.len() <= 32 && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}
pub fn load() -> Result<Vec<Snippet>> {
    let list: Vec<Snippet> = session::read(FILE)?.unwrap_or_default();
    let mut ids = std::collections::HashSet::new();
    for s in &list {
        s.validate()?;
        ensure!(
            s.id != 0 && ids.insert(s.id),
            "Duplicate or missing snippet id"
        );
    }
    Ok(list)
}
pub fn save(list: &[Snippet]) -> Result<()> {
    session::write(FILE, &list)
}
pub fn new_id(list: &[Snippet]) -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let mut id = now.max(1);
    while list.iter().any(|s| s.id == id) {
        id += 1;
    }
    id
}
/// One-time migration of the legacy `preferences.commands` list.
pub fn migrate_legacy(commands: &[(String, String)]) -> Result<usize> {
    let mut list = load()?;
    let mut added = 0;
    for (name, command) in commands {
        if list
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(name.trim()))
        {
            continue;
        }
        let mut s = Snippet {
            id: new_id(&list),
            name: name.trim().to_owned(),
            command: command.clone(),
            ..Default::default()
        };
        if s.validate().is_err() {
            continue;
        }
        s.updated = now();
        list.push(s);
        added += 1;
    }
    if added > 0 {
        save(&list)?;
    }
    Ok(added)
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
pub fn export_json(list: &[Snippet], path: &std::path::Path) -> Result<()> {
    crate::session::atomic(path, &serde_json::to_vec_pretty(list)?)
}
pub fn import_json(path: &std::path::Path) -> Result<(Vec<Snippet>, usize)> {
    let bytes = std::fs::read(path).context("read snippets import")?;
    ensure!(bytes.len() <= 4 * 1024 * 1024, "Import file too large");
    let incoming: Vec<Snippet> = serde_json::from_slice(&bytes).context("parse snippets JSON")?;
    let mut list = load()?;
    let mut added = 0;
    for mut s in incoming {
        s.validate()?;
        s.id = new_id(&list);
        s.updated = now();
        s.last_used = 0;
        list.push(s);
        added += 1;
    }
    save(&list)?;
    Ok((list, added))
}
pub fn sorted_view(
    list: &[Snippet],
    query: &str,
    folder: &str,
    tag: &str,
    favorites: bool,
    recent: bool,
) -> Vec<usize> {
    let mut idx: Vec<usize> = list
        .iter()
        .enumerate()
        .filter(|(_, s)| s.matches(query))
        .filter(|(_, s)| folder.is_empty() || s.folder == folder)
        .filter(|(_, s)| tag.is_empty() || s.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
        .filter(|(_, s)| !favorites || s.favorite)
        .filter(|(_, s)| !recent || s.last_used > 0)
        .map(|(i, _)| i)
        .collect();
    idx.sort_by(|&a, &b| {
        let (x, y) = (&list[a], &list[b]);
        if recent {
            y.last_used.cmp(&x.last_used)
        } else {
            y.pinned
                .cmp(&x.pinned)
                .then_with(|| y.favorite.cmp(&x.favorite))
                .then_with(|| x.folder.cmp(&y.folder))
                .then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase()))
        }
    });
    idx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn literal_and_explicit_parameters() {
        for cmd in ["","docker inspect -f '{{.Name}} {{.State.Status}} {{.Config.Image}} {{.HostConfig.NetworkMode}}'","docker ps --format '{{.Names}}'","$HOME ${PATH} ${s} $env:HOME $(pwd) {{x}}","cat <<'EOF'\nПривет 🐧\nEOF\n",r#"{"a":{"b":"@{x}"}}"#,"key: {{ .Values.x }}","\x1b[31m$USER"]{
            let s:Snippet=serde_json::from_value(serde_json::json!({"command":cmd})).unwrap();
            assert_eq!(s.expand(&BTreeMap::new(),true).unwrap(),cmd);
        }
        let mut s = Snippet {
            parameterized: true,
            command: "@@{x} @{x} @{y} ${HOME}".into(),
            parameters: vec![
                Parameter {
                    name: "x".into(),
                    ..Default::default()
                },
                Parameter {
                    name: "y".into(),
                    optional: true,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(s.expand(&s.defaults(), true).is_err());
        s.parameters[0].default = "@{y}".into();
        assert_eq!(s.expand(&s.defaults(), true).unwrap(), "@{x} @{y}  ${HOME}");
    }
    #[test]
    fn sorted_favorites_and_pins() {
        let list = vec![
            Snippet {
                id: 1,
                name: "b".into(),
                command: "b".into(),
                ..Default::default()
            },
            Snippet {
                id: 2,
                name: "a".into(),
                command: "a".into(),
                favorite: true,
                ..Default::default()
            },
            Snippet {
                id: 3,
                name: "c".into(),
                command: "c".into(),
                pinned: true,
                ..Default::default()
            },
        ];
        assert_eq!(sorted_view(&list, "", "", "", false, false), vec![2, 1, 0]);
        assert_eq!(sorted_view(&list, "", "", "", true, false), vec![1]);
    }
}
