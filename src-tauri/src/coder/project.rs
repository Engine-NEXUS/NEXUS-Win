//! Which project folder a task belongs to. The agent will change files there, so NEXUS never guesses: the project in
//! the editor in front, the project that was named, or a question.

use super::grounding::{extract_project_name_from_title, front_title, is_known_ide_suffix, project_roots};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FILE: &str = "agent_projects.json";
const KEEP: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub name: String,
    pub path: PathBuf,
}

impl Project {
    fn at(path: PathBuf) -> Option<Project> {
        Some(Project { name: path.file_name()?.to_string_lossy().into_owned(), path })
    }
}

/// "My-App", "my app" and "myapp" are the same name when spoken.
fn key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The project called `name`: one used before, else the only folder of that name under `roots`.
pub fn called(name: &str, recent: &[Project], roots: &[PathBuf]) -> Option<Project> {
    let k = key(name);
    if k.is_empty() {
        return None;
    }
    if let Some(p) = recent.iter().find(|p| key(&p.name) == k) {
        return Some(p.clone());
    }
    let mut found: Vec<PathBuf> = roots
        .iter()
        .filter_map(|r| std::fs::read_dir(r).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| key(&n.to_string_lossy()) == k))
        .collect();
    found.sort();
    found.dedup();
    if found.len() == 1 { found.pop().and_then(Project::at) } else { None }
}

/// The project open in the editor whose window has this title.
pub fn from_title(title: &str, recent: &[Project], roots: &[PathBuf]) -> Option<Project> {
    let editor = title.split(" - ").any(|part| is_known_ide_suffix(part.trim()));
    let name = extract_project_name_from_title(title).filter(|_| editor)?;
    called(&name, recent, roots)
}

/// The folders projects are kept in.
pub fn roots() -> Vec<PathBuf> {
    project_roots()
}

pub fn in_front(recent: &[Project]) -> Option<Project> {
    from_title(&front_title(), recent, &project_roots())
}

/// "... in the zync project": the project named at the end of a task.
pub fn named_in(task: &str) -> Option<String> {
    static AT_END: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)\bin (?:the |my )?((?:[\w.-]+ ){1,3})(?:project|repo|repository|folder)[.!?]?$").expect("project at the end")
    });
    let name = AT_END.captures(task.trim())?.get(1)?.as_str().trim().to_string();
    const NO_NAME: &[&str] = &["the", "my", "our", "this", "that", "current", "same", "a", "an", "new", "another", "every", "each"];
    (!name.split_whitespace().all(|w| NO_NAME.contains(&w.to_lowercase().as_str()))).then_some(name)
}

/// The name in an answer to "Which project?": "use the zync project, please".
pub fn answered(text: &str) -> String {
    const FILLER: &[&str] = &[
        "in", "the", "my", "project", "folder", "repo", "repository", "use", "it's", "its", "it", "is", "called", "please", "sir", "nexus", "take",
        "open", "one",
    ];
    let words: Vec<&str> = text.split_whitespace().map(|w| w.trim_matches(|c: char| matches!(c, ',' | '.' | '!' | '?'))).collect();
    let kept: Vec<&str> = words.iter().copied().filter(|w| !FILLER.contains(&w.to_lowercase().as_str())).collect();
    kept.join(" ")
}

pub fn recent(data_dir: &Path) -> Vec<Project> {
    let list: Vec<Project> = std::fs::read_to_string(data_dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    list.into_iter().filter(|p| p.path.is_dir()).collect()
}

pub fn remember(data_dir: &Path, project: &Project) {
    let mut list = recent(data_dir);
    list.retain(|p| p.path != project.path);
    list.insert(0, project.clone());
    list.truncate(KEEP);
    if let Err(e) = serde_json::to_string_pretty(&list).map_err(|e| e.to_string()).and_then(|t| std::fs::write(data_dir.join(FILE), t).map_err(|e| e.to_string())) {
        tracing::warn!("[AGENT-TASK] could not save the project list: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(name: &str, dirs: &[&str]) -> Tmp {
        let root = std::env::temp_dir().join(format!("nexus-project-{name}-{}", std::process::id()));
        for d in dirs {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        Tmp(root)
    }

    #[test]
    fn only_the_whole_name_of_one_folder_counts() {
        let t = tmp("name", &["a/My-App", "a/my-app-old", "a/twin", "b/twin"]);
        let roots = [t.0.join("a"), t.0.join("b"), t.0.join("a")];
        for said in ["my app", "My-App", "myapp"] {
            assert_eq!(called(said, &[], &roots).unwrap().path, t.0.join("a/My-App"), "{said}");
        }
        // an agent that edits must not land in a folder that is only similar, or in one of two
        for said in ["app", "my", "my app 2", "twin", "", "--"] {
            assert_eq!(called(said, &[], &roots), None, "{said}");
        }
        // unless one of the two was used before
        let used = [Project { name: "twin".into(), path: t.0.join("b/twin") }];
        assert_eq!(called("twin", &used, &roots).unwrap().path, t.0.join("b/twin"));
    }

    #[test]
    fn the_editor_in_front_names_the_project_and_a_browser_does_not() {
        let t = tmp("title", &["zync"]);
        let roots = [t.0.clone()];
        for title in ["main.rs - zync - Visual Studio Code", "zync - Cursor", "zync - Antigravity", "● a.ts - zync - Windsurf"] {
            assert_eq!(from_title(title, &[], &roots).unwrap().name, "zync", "{title}");
        }
        for title in ["Issues - zync - Google Chrome", "main.rs - Visual Studio Code", "a - other - Visual Studio Code", "zync", ""] {
            assert_eq!(from_title(title, &[], &roots), None, "{title}");
        }
    }

    #[test]
    fn a_project_named_in_the_sentence_is_found() {
        assert_eq!(named_in("fix the login bug in the zync project").as_deref(), Some("zync"));
        assert_eq!(named_in("add a line to the readme in my side app repo.").as_deref(), Some("side app"));
        for t in ["fix the bugs in this project", "fix the login bug", "list the files in the project", "work in a new folder", "fix it in our repo"] {
            assert_eq!(named_in(t), None, "{t}");
        }
        assert_eq!(answered("Use the zync project, please."), "zync");
        assert_eq!(answered("in Side App"), "Side App");
    }

    #[test]
    fn the_last_project_comes_first_and_deleted_ones_disappear() {
        let t = tmp("recent", &["data", "a", "b"]);
        let (data, p) = (t.0.join("data"), |n: &str| Project::at(t.0.join(n)).unwrap());
        assert!(recent(&data).is_empty());
        for n in ["a", "b", "a"] {
            remember(&data, &p(n));
        }
        assert_eq!(recent(&data), [p("a"), p("b")]);
        std::fs::remove_dir(t.0.join("a")).unwrap();
        assert_eq!(recent(&data), [p("b")]);
    }
}
