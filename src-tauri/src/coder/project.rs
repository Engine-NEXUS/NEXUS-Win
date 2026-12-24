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

/// Which project a task belongs to, or what to say about it when nobody can tell.
#[derive(Debug, PartialEq, Eq)]
pub enum Which {
    This(Project),
    /// Ask. The name is one that was said for a project and that no folder has.
    Ask(Option<String>),
}

/// A project named in the sentence beats the one in front; one that is not found is a question, not a guess. "The src
/// folder" is mostly a folder INSIDE the project in front, so there that project counts when it really has one.
pub fn of_task(task: &str, front: Option<Project>, recent: &[Project], roots: &[PathBuf]) -> Which {
    let Some((name, folder)) = named_in(task) else {
        return front.map_or(Which::Ask(None), Which::This);
    };
    if let Some(p) = front.filter(|p| folder && has_folder(&p.path, &key(&name), 3)) {
        return Which::This(p);
    }
    called(&name, recent, roots).map_or(Which::Ask((!folder).then_some(name)), Which::This)
}

/// Is there a folder with the key `name` in `dir`, at most `depth` levels down? Folders with fetched or built files are skipped.
fn has_folder(dir: &Path, name: &str, depth: usize) -> bool {
    const NOT_OURS: &[&str] = &["node_modules", "target", "dist", "build", "venv", "__pycache__"];
    let inside: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flat_map(|d| d.flatten())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect();
    let called = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    !name.is_empty()
        && (inside.iter().any(|p| key(&called(p)) == name)
            || depth > 1
                && inside.iter().filter(|p| !called(p).starts_with('.') && !NOT_OURS.contains(&called(p).as_str())).any(|p| has_folder(p, name, depth - 1)))
}

/// "... in the zync project": the name at the end of a task, and whether it was only called a folder.
fn named_in(task: &str) -> Option<(String, bool)> {
    static AT_END: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)\bin (?:the |my )?((?:[\w.-]+ ){1,3})(project|repo|repository|folder)[.!?]?$").expect("project at the end")
    });
    let found = AT_END.captures(task.trim())?;
    let name = found[1].trim().to_string();
    let folder = found[2].eq_ignore_ascii_case("folder");
    const NO_NAME: &[&str] = &["the", "my", "our", "this", "that", "current", "same", "a", "an", "new", "another", "every", "each"];
    (!name.split_whitespace().all(|w| NO_NAME.contains(&w.to_lowercase().as_str()))).then_some((name, folder))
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
        assert_eq!(named_in("fix the login bug in the zync project"), Some(("zync".into(), false)));
        assert_eq!(named_in("add a line to the readme in my side app repo."), Some(("side app".into(), false)));
        assert_eq!(named_in("fix the tests in the src folder"), Some(("src".into(), true)));
        for t in ["fix the bugs in this project", "fix the login bug", "list the files in the project", "work in a new folder", "fix it in our repo"] {
            assert_eq!(named_in(t), None, "{t}");
        }
        assert_eq!(answered("Use the zync project, please."), "zync");
        assert_eq!(answered("in Side App"), "Side App");
    }

    #[test]
    fn a_folder_inside_the_project_in_front_is_not_a_project_nobody_can_find() {
        let t = tmp("folder", &["zync/app/src", "zync/node_modules/lodash", "other/docs"]);
        let roots = [t.0.clone()];
        let p = |n: &str| Project::at(t.0.join(n)).unwrap();
        let of = |task: &str, front: Option<&str>| of_task(task, front.map(p), &[], &roots);
        assert_eq!(of("fix the tests in the src folder", Some("zync")), Which::This(p("zync")));
        assert_eq!(of("fix the tests in the src folder", None), Which::Ask(None), "asked which project, not told that src is missing");
        // called a folder, but it is a project
        assert_eq!(of("fix the tests in the other folder", Some("zync")), Which::This(p("other")));
        // the project in front has no such folder: still no guess
        assert_eq!(of("fix the tests in the docs folder", Some("zync")), Which::Ask(None));
        assert_eq!(of("fix the tests in the lodash folder", Some("zync")), Which::Ask(None), "fetched code is not the owner's");
        assert_eq!(of("fix the tests in the src project", Some("zync")), Which::Ask(Some("src".into())));
        assert_eq!(of("fix the tests in the other project", Some("zync")), Which::This(p("other")));
        assert_eq!((of("fix the tests", Some("zync")), of("fix the tests", None)), (Which::This(p("zync")), Which::Ask(None)));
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
