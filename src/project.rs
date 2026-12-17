//! A project is data until the user accepts the resolved launch plan.
use crate::{profile::Profile, session, workspace::Tree};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub type Env = BTreeMap<String, String>;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub version: u8,
    pub name: String,
    #[serde(default)]
    pub env: Env,
    #[serde(default)]
    pub tasks: Vec<Job>,
    pub tabs: Vec<Tab>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tab {
    pub name: String,
    pub layout: Node,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Node {
    Split {
        split: Axis,
        #[serde(default = "half")]
        ratio: f32,
        children: Box<[Node; 2]>,
    },
    Leaf {
        name: String,
        #[serde(default = "here")]
        cwd: PathBuf,
        #[serde(default)]
        profile: Profile,
    },
}
fn half() -> f32 {
    0.5
}
fn here() -> PathBuf {
    ".".into()
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    Right,
    Down,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub name: String,
    pub command: String,
    #[serde(default = "here")]
    pub cwd: PathBuf,
    #[serde(default)]
    pub delay: u64,
    #[serde(default)]
    pub interval: Option<u64>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub root: PathBuf,
    pub project: Project,
}
fn dir(root: &Path, path: &Path) -> Result<PathBuf> {
    let path = root.join(path);
    let absolute = path
        .canonicalize()
        .with_context(|| format!("Каталог {}", path.display()))?;
    ensure!(absolute.is_dir(), "Не каталог {}", absolute.display());
    Ok(absolute)
}
fn name(value: &str) -> Result<()> {
    ensure!(
        session::valid_name(value),
        "Имя должно содержать от 1 до 40 символов"
    );
    Ok(())
}
impl Node {
    fn resolve(&mut self, root: &Path, count: &mut usize, details: &mut String) -> Result<()> {
        match self {
            Self::Split {
                ratio, children, ..
            } => {
                ensure!((0.15..=0.85).contains(ratio), "Доля сплита от 0.15 до 0.85");
                for child in children.iter_mut() {
                    child.resolve(root, count, details)?;
                }
            }
            Self::Leaf {
                name: label,
                cwd,
                profile,
            } => {
                name(label)?;
                *count += 1;
                ensure!(*count <= 128, "Больше 128 панелей");
                if let Profile::Container { id, .. } = profile {
                    crate::profile::check_id(id)?;
                    ensure!(
                        cwd.is_absolute(),
                        "Путь в контейнере должен быть абсолютным"
                    );
                } else {
                    *cwd = dir(root, cwd)?;
                    if let Profile::Ssh { id, mode } = profile {
                        let c = crate::ssh::find(*id)?;
                        let args = c.arguments(*mode)?;
                        details.push_str(&format!("SSH · {} · {:?}\n", c.name, args));
                    }
                }
            }
        }
        Ok(())
    }
    pub fn tree(
        &self,
        serial: &mut usize,
        panes: &mut Vec<(usize, String, Profile, PathBuf)>,
    ) -> Tree {
        match self {
            Self::Split {
                split,
                ratio,
                children,
            } => Tree::Split {
                horizontal: matches!(split, Axis::Right),
                fraction: *ratio,
                children: Box::new([
                    children[0].tree(serial, panes),
                    children[1].tree(serial, panes),
                ]),
            },
            Self::Leaf { name, cwd, profile } => {
                *serial += 1;
                panes.push((*serial, name.clone(), profile.clone(), cwd.clone()));
                Tree::Leaf(*serial)
            }
        }
    }
}
impl Record {
    pub fn resolve(&self) -> Result<(Project, String, usize)> {
        ensure!(self.root.is_absolute(), "Укажите абсолютный путь к проекту");
        let root = dir(&self.root, Path::new("."))?;
        let mut p = self.project.clone();
        name(&p.name)?;
        ensure!(
            p.version == 1 && !p.tabs.is_empty() && p.tabs.len() <= 128 && p.tasks.len() <= 32,
            "Нужна версия 1, от 1 до 128 вкладок, до 32 задач"
        );
        ensure!(
            p.env.len() <= 128 && serde_json::to_vec(&p.env)?.len() <= 32768,
            "Слишком много переменных"
        );
        for (k, v) in &p.env {
            ensure!(
                !k.is_empty()
                    && !k.as_bytes()[0].is_ascii_digit()
                    && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !v.contains('\0'),
                "Ошибка переменной окружения {k:?}"
            );
        }
        let mut count = 0;
        let mut details = String::new();
        for t in &mut p.tabs {
            name(&t.name)?;
            t.layout.resolve(&root, &mut count, &mut details)?;
        }
        for j in &mut p.tasks {
            name(&j.name)?;
            j.cwd = dir(&root, &j.cwd)?;
            ensure!(
                !j.command.trim().is_empty()
                    && !j.command.contains('\0')
                    && j.command.len() <= 16384
                    && j.delay <= 31536000
                    && j.interval.is_none_or(|n| (5..=31536000).contains(&n)),
                "Проверьте команду и расписание задачи {}",
                j.name
            );
        }
        details.insert_str(
            0,
            &format!(
                "{}   ·   вкладок {}   ·   панелей {}   ·   задач {}\n",
                p.name,
                p.tabs.len(),
                count,
                p.tasks.len()
            ),
        );
        details.push_str(&serde_json::to_string_pretty(&p)?);
        ensure!(
            !details
                .chars()
                .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
            "Недопустимое направление текста"
        );
        Ok((p, details, count))
    }
}
