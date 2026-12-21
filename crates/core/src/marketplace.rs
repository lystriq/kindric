//! Adding a plugin of the marketplace to a project (decisions 615, 616, 860): git fetches it at
//! the commit the directory lists, kindric lists its hooks and servers and runs its pattern reader
//! on it. Nothing found puts it among the project's mods, something doubtful asks the user first,
//! something grave refuses it. The files part is in kindric-accounts (`marketplace`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use kindric_accounts::marketplace::{Contents, Installed};
pub use kindric_accounts::scan::Finding as PatternFinding;
use kindric_accounts::console::hide_console;
use kindric_accounts::marketplace::{self, Inside, Marker, Plugin, Verdict};
use kindric_accounts::Paths;
use serde::Serialize;

use crate::away::now;

/// What adding a plugin did: its verdict, what kindric found in it, and whether it is in the
/// project now.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddResult {
    pub verdict: Verdict,
    pub inside: Inside,
    pub installed: bool,
    /// What to give back to `add` to accept what was found, when the verdict is doubtful.
    pub accept: Option<String>,
    /// What kindric's pattern reader found; a high one refuses the plugin.
    pub patterns: Vec<PatternFinding>,
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn library(error: kindric_accounts::Error) -> io::Error {
    other(error.to_string())
}

/// `<data of kindric>/marketplace/<id>@<commit>`: the plugin at that commit.
fn cache_dir(paths: &Paths, plugin: &Plugin) -> io::Result<PathBuf> {
    marketplace::fetched_dir(paths, &plugin.id, &plugin.commit).ok_or_else(|| other("kindric has no data folder"))
}

/// The plugin `id` of the directory, read from it again: the page only names it.
fn listed(paths: &Paths, id: &str) -> io::Result<Plugin> {
    let catalog = marketplace::catalog(paths).map_err(library)?;
    catalog.plugins.into_iter().find(|plugin| plugin.id == id).ok_or_else(|| other(format!("no plugin {id} in the directory")))
}

/// `git args` in `dir`, never asking for a password: a private repository fails at once.
fn run_git(dir: &Path, args: &[&str], plugin: &Plugin) -> io::Result<()> {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    hide_console(&mut command);
    let output = command.output().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => other("git not found: install git to add plugins"),
        _ => other(format!("git could not be run: {error}")),
    })?;
    if output.status.success() {
        return Ok(());
    }
    Err(other(format!("{} not fetched: {}", plugin.repository, String::from_utf8_lossy(&output.stderr).trim())))
}

/// The folder of the plugin at the listed commit, fetched once: only that commit, no tags. Only
/// the plugin's own folder is kept, not the rest of its repository.
fn fetch(plugin: &Plugin, cache: &Path) -> io::Result<PathBuf> {
    let kept = cache.join("plugin");
    if kept.is_dir() {
        return Ok(kept);
    }
    let partial = cache.join("repo.partial");
    let _ = fs::remove_dir_all(&partial);
    fs::create_dir_all(&partial)?;
    run_git(&partial, &["init", "-q"], plugin)?;
    run_git(&partial, &["fetch", "-q", "--depth", "1", "--no-tags", &plugin.repository, &plugin.commit], plugin)?;
    run_git(&partial, &["-c", "advice.detachedHead=false", "checkout", "-q", "FETCH_HEAD"], plugin)?;
    let root = plugin_root(&partial, plugin)?;
    fs::rename(&root, &kept)?;
    let _ = fs::remove_dir_all(kept.join(".git"));
    let _ = fs::remove_dir_all(&partial);
    Ok(kept)
}

/// The folder of the plugin in its repository; never outside it.
fn plugin_root(repo: &Path, plugin: &Plugin) -> io::Result<PathBuf> {
    let Some(path) = &plugin.path else {
        return Ok(repo.to_path_buf());
    };
    let root = repo.join(path);
    let inside = fs::canonicalize(&root).ok().zip(fs::canonicalize(repo).ok()).is_some_and(|(root, repo)| root.starts_with(&repo) && root != repo);
    if !inside || !root.is_dir() {
        return Err(other(format!("{path} is not a folder of {}", plugin.repository)));
    }
    Ok(root)
}

/// Fetches the plugin `id` of the directory, lists what it holds, reads it with the pattern reader
/// and puts it among the mods of the project `zone`, or of every session when it is none, unless
/// something was found: grave, it is refused; doubtful, it is added only when `accepted` is the
/// code of exactly these findings. The plugin is read from the directory again: the page only
/// names it.
pub fn add(paths: &Paths, zone: Option<&str>, id: &str, accepted: Option<&str>) -> io::Result<AddResult> {
    let plugin = listed(paths, id)?;
    let root = fetch(&plugin, &cache_dir(paths, &plugin)?)?;
    let inside = marketplace::inspect(&root)?;
    let patterns = marketplace::read_patterns(&root).map_err(library)?;
    let verdict = marketplace::verdict_on(&patterns);
    let installed = verdict.allows(accepted);
    if installed {
        let marker = Marker { id: plugin.id.clone(), slug: plugin.slug.clone(), commit: plugin.commit.clone(), reviewed_at: now() };
        marketplace::install(paths, zone, &root, &marker).map_err(library)?;
    }
    let accept = if installed { None } else { verdict.accept_code() };
    Ok(AddResult { verdict, inside, installed, accept, patterns })
}

/// What the plugin `id` holds, read by kindric from its files at the listed commit: fetched with
/// git once, never added.
pub fn contents(paths: &Paths, id: &str) -> io::Result<Contents> {
    let plugin = listed(paths, id)?;
    let root = fetch(&plugin, &cache_dir(paths, &plugin)?)?;
    Ok(marketplace::inspect(&root)?.into())
}

/// Takes a plugin kindric added out of the project `zone`, or out of every session when it is none.
pub fn remove(paths: &Paths, zone: Option<&str>, slug: &str) -> io::Result<()> {
    marketplace::remove(paths, zone, slug).map_err(library)
}

/// The plugins kindric added, project by project.
pub fn installed(paths: &Paths) -> io::Result<Vec<Installed>> {
    marketplace::installed(paths).map_err(library)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paths with the real accounts, directory and memory, and a configuration of their own under
    /// `root`: the projects of the machine are not touched. The fetched plugins go to kindric's
    /// data folder.
    fn real_paths(root: &Path) -> Paths {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap();
        let data = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
        let paths = Paths::from_roots(root.join("config"), data, home);
        fs::create_dir_all(&paths.config_dir).unwrap();
        paths
    }

    /// `cargo test -p kindric-core real_plugin -- --ignored --nocapture`
    #[test]
    #[ignore = "fetches from GitHub"]
    fn real_plugin_is_fetched_read_and_added() {
        let root = std::env::temp_dir().join(format!("kindric-market-real-{}", std::process::id()));
        let paths = real_paths(&root);
        let id = "plugin_016WkCjDZNAp2VwfqCc2ys5r";
        let mut result = add(&paths, Some("kindric"), id, None).unwrap();
        println!("{}", serde_json::to_string_pretty(&result).unwrap());
        if let Some(code) = result.accept.clone() {
            assert!(!result.installed);
            result = add(&paths, Some("kindric"), id, Some(&code)).unwrap();
        }
        assert!(result.installed);
        let dir = kindric_accounts::projects::mods_dir(&paths, "kindric").join("frontend-design");
        assert!(dir.join(marketplace::MARKER).is_file());
        remove(&paths, Some("kindric"), "frontend-design").unwrap();
        assert!(!dir.exists());
        fs::remove_dir_all(root).unwrap();
    }

    /// `cargo test -p kindric-core real_contents -- --ignored --nocapture`.
    #[test]
    #[ignore = "fetches from GitHub"]
    fn real_contents_are_read_without_adding() {
        let root = std::env::temp_dir().join(format!("kindric-market-contents-{}", std::process::id()));
        let paths = real_paths(&root);
        let id = "plugin_014YTMNg1V7QuwSDcDMe5Ch4";
        let found = contents(&paths, id).unwrap();
        println!("{}", serde_json::to_string_pretty(&found).unwrap());
        assert_eq!(found.source, marketplace::ContentsSource::Fetched);
        let plugin = listed(&paths, id).unwrap();
        assert_eq!(plugin.contents.as_ref(), Some(&found), "the catalog now knows it from its fetched files");
        fs::remove_dir_all(root).unwrap();
    }
}
