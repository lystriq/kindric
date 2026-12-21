//! What kindric checks in a package it installed (`package_install`): every
//! package of the tree against the list of known malicious packages, and each one through the
//! pattern reader, on its own files. A doubtful finding counts only in the package asked for and in
//! those by the same author (same npm scope, or same repository): `by_the_author`.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use kindric_accounts::files;
use kindric_accounts::marketplace::{self, Safety, Verdict};
use kindric_accounts::scan::{self, Finding, Rules};
use serde_json::Value;

use crate::known_malware::{Ecosystem, Index};
use crate::package_install::{Installed, pep503};

/// Larger files are left out of the pattern reader, as for a plugin.
const PATTERN_FILE_LIMIT: u64 = 8_000_000;

/// One package of an installed tree: its name, its version and its files, `(path inside it,
/// content)`.
pub struct TreePackage {
    pub name: String,
    pub version: String,
    pub files: Vec<(String, Vec<u8>)>,
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// The packages of the tree known to be malicious: `(name, version, id of the entry)`.
pub fn known(index: &Index, ecosystem: Ecosystem, installed: &Installed) -> Vec<(String, String, String)> {
    installed.packages.iter().filter_map(|(name, version)| index.known(ecosystem, name, version).map(|id| (name.clone(), version.clone(), id.to_string()))).collect()
}

/// What the pattern reader finds in each package of the tree, package by package.
pub fn patterns(ecosystem: Ecosystem, installed: &Installed) -> io::Result<Vec<(String, Vec<Finding>)>> {
    patterns_of(&tree(ecosystem, installed)?)
}

/// The packages of what was installed, each with its own files.
pub fn tree(ecosystem: Ecosystem, installed: &Installed) -> io::Result<Vec<TreePackage>> {
    match ecosystem {
        Ecosystem::Npm => npm_tree(&installed.dir.join("node_modules")),
        Ecosystem::Pypi => python_tree(&installed.dir.join("venv")),
    }
}

/// What the pattern reader finds in each package of `tree`, package by package.
pub fn patterns_of(tree: &[TreePackage]) -> io::Result<Vec<(String, Vec<Finding>)>> {
    let rules = Rules::new().map_err(|error| other(format!("the pattern reader does not start: {error}")))?;
    Ok(tree.iter().map(|package| (format!("{}@{}", package.name, package.version), rules.scan(&package.files))).collect())
}

/// The verdict when kindric refuses the tree: a package of it known to be
/// malicious, or one the pattern reader blocks. `None` otherwise.
pub fn refusal(known: &[(String, String, String)], patterns: &[(String, Vec<Finding>)]) -> Option<Verdict> {
    let mut findings: Vec<marketplace::Finding> = known
        .iter()
        .map(|(name, version, id)| marketplace::Finding { file: format!("{name}@{version}"), line: None, kind: "code".into(), why: format!("known to be malicious ({id})") })
        .collect();
    for (package, found) in patterns.iter().filter(|(_, found)| scan::blocks(found)) {
        findings.extend(marketplace::verdict_on(found).findings.into_iter().map(|finding| marketplace::Finding { file: format!("{package}: {}", finding.file), ..finding }));
    }
    if findings.is_empty() {
        return None;
    }
    let mut reasons = Vec::new();
    if !known.is_empty() {
        reasons.push(format!("{} known to be malicious", if known.len() == 1 { "a package of it is".to_string() } else { format!("{} packages of it are", known.len()) }));
    }
    let blocked = patterns.iter().filter(|(_, found)| scan::blocks(found)).count();
    if blocked > 0 {
        reasons.push(format!("kindric's own reading blocks {}", if blocked == 1 { "a package of it".to_string() } else { format!("{blocked} packages of it") }));
    }
    Some(Verdict { verdict: Safety::Flagged, findings, summary: format!("{}: not added", reasons.join(", and ")) })
}

fn same_name(ecosystem: Ecosystem, a: &str, b: &str) -> bool {
    match ecosystem {
        Ecosystem::Npm => a == b,
        Ecosystem::Pypi => pep503(a) == pep503(b),
    }
}

/// `host/owner/repository` of an address of a repository, in lower case, without scheme, `git+`,
/// `.git` or anything after the repository; `None` for an address that names no repository.
fn repository(url: &str) -> Option<String> {
    let url = url.trim().to_lowercase();
    let url = url.strip_prefix("git+").unwrap_or(&url);
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest.rsplit_once('@').map_or(rest, |(_, after)| after).to_string(),
        None => match url.split_once(':') {
            Some(("github", path)) => format!("github.com/{path}"),
            Some(("gitlab", path)) => format!("gitlab.com/{path}"),
            Some(("bitbucket", path)) => format!("bitbucket.org/{path}"),
            Some((host, path)) if host.contains('@') => format!("{}/{path}", host.rsplit_once('@').map_or(host, |(_, after)| after)),
            Some(_) => return None,
            None => format!("github.com/{url}"),
        },
    };
    let mut parts = rest.split(['/', '#', '?']).filter(|part| !part.is_empty());
    let host = parts.next()?.split(':').next()?.to_string();
    let owner = parts.next()?;
    let name = parts.next()?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    if !host.contains('.') || name.is_empty() {
        return None;
    }
    Some(format!("{host}/{owner}/{name}"))
}

fn file_of(package: &TreePackage, wanted: impl Fn(&str) -> bool) -> Option<&[u8]> {
    package.files.iter().find(|(path, _)| wanted(path)).map(|(_, bytes)| bytes.as_slice())
}

/// The repositories a package names: `repository` of its `package.json`, or the project addresses
/// of its `METADATA`.
fn repositories(ecosystem: Ecosystem, package: &TreePackage) -> BTreeSet<String> {
    match ecosystem {
        Ecosystem::Npm => {
            let manifest: Value = file_of(package, |path| path == "package.json").and_then(|bytes| serde_json::from_slice(bytes).ok()).unwrap_or_default();
            let field = manifest.get("repository");
            let url = field.and_then(Value::as_str).or_else(|| field.and_then(|field| field.get("url")).and_then(Value::as_str));
            url.and_then(repository).into_iter().collect()
        },
        Ecosystem::Pypi => {
            let metadata = file_of(package, |path| path.ends_with(".dist-info/METADATA")).map(String::from_utf8_lossy).unwrap_or_default();
            metadata
                .lines()
                .take_while(|line| !line.is_empty())
                .filter_map(|line| line.strip_prefix("Project-URL:").map(|value| value.rsplit(',').next().unwrap_or(value)).or_else(|| line.strip_prefix("Home-page:")))
                .filter_map(repository)
                .collect()
        },
    }
}

fn scope(name: &str) -> Option<&str> {
    name.strip_prefix('@').and_then(|rest| rest.split_once('/')).map(|(scope, _)| scope)
}

/// The packages whose doubtful findings count: `asked` first, then those of `tree` by the same author, in the
/// same npm scope or naming one of its repositories. An error when `asked` is not in the tree.
pub fn by_the_author<'a>(ecosystem: Ecosystem, asked: &str, tree: &'a [TreePackage]) -> io::Result<Vec<&'a TreePackage>> {
    let first = tree.iter().find(|package| same_name(ecosystem, &package.name, asked)).ok_or_else(|| other(format!("{asked} is not in what was installed")))?;
    let own = repositories(ecosystem, first);
    let own_scope = scope(&first.name);
    let mut read = vec![first];
    for package in tree.iter().filter(|package| !std::ptr::eq(*package, first)) {
        let scoped = own_scope.is_some() && scope(&package.name) == own_scope;
        if scoped || !repositories(ecosystem, package).is_disjoint(&own) {
            read.push(package);
        }
    }
    Ok(read)
}

fn read_limited(file: &Path) -> io::Result<Option<Vec<u8>>> {
    if fs::metadata(file)?.len() > PATTERN_FILE_LIMIT {
        return Ok(None);
    }
    fs::read(file).map(Some)
}

/// The packages under a `node_modules` folder, nested ones included, each without the packages
/// it holds in its own `node_modules`.
fn npm_tree(modules: &Path) -> io::Result<Vec<TreePackage>> {
    let mut found = Vec::new();
    for dir in package_dirs(modules) {
        let manifest: serde_json::Value = serde_json::from_str(&fs::read_to_string(dir.join("package.json")).unwrap_or_default()).unwrap_or_default();
        let text = |key: &str| manifest.get(key).and_then(serde_json::Value::as_str).unwrap_or("?").to_string();
        let mut files = Vec::new();
        for file in files::files_under(&dir)? {
            let relative = file.strip_prefix(&dir).map_err(other_of)?.to_string_lossy().replace('\\', "/");
            if relative.split('/').any(|part| part == "node_modules") {
                continue;
            }
            if let Some(bytes) = read_limited(&file)? {
                files.push((relative, bytes));
            }
        }
        found.push(TreePackage { name: text("name"), version: text("version"), files });
        found.extend(npm_tree(&dir.join("node_modules"))?);
    }
    Ok(found)
}

fn other_of(error: impl std::fmt::Display) -> io::Error {
    other(error.to_string())
}

/// A folder itself, not a link: a dependency written `file:../…` is a link npm lays to any folder
/// of the machine, which is not read.
fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
}

/// The folders of the packages right under `modules`: `a`, and `@scope/b`; links left out.
fn package_dirs(modules: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(modules) else { return Vec::new() };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !is_real_dir(&path) {
            continue;
        }
        if name.starts_with('@') {
            dirs.extend(fs::read_dir(&path).into_iter().flatten().flatten().map(|inner| inner.path()).filter(|inner| is_real_dir(inner) && inner.join("package.json").is_file()));
        } else if path.join("package.json").is_file() {
            dirs.push(path);
        }
    }
    dirs.sort();
    dirs
}

/// The packages of a Python environment, each with the files its `RECORD` lists.
fn python_tree(venv: &Path) -> io::Result<Vec<TreePackage>> {
    let mut found = Vec::new();
    // Compared as the system resolves them: `../` in a RECORD must not lead out of the environment.
    let inside = fs::canonicalize(venv)?;
    for site in site_packages(venv) {
        let mut infos: Vec<PathBuf> = fs::read_dir(&site)?.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|extension| extension == "dist-info")).collect();
        infos.sort();
        for info in infos {
            let stem = info.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
            let (name, version) = stem.rsplit_once('-').map_or((stem.clone(), "?".to_string()), |(name, version)| (name.to_string(), version.to_string()));
            let record = fs::read_to_string(info.join("RECORD")).unwrap_or_default();
            let mut files = Vec::new();
            for line in record.lines() {
                let Some(path) = line.split(',').next().filter(|path| !path.is_empty()) else { continue };
                let file = site.join(path);
                if !file.is_file() || !fs::canonicalize(&file).is_ok_and(|real| real.starts_with(&inside)) {
                    continue;
                }
                if let Some(bytes) = read_limited(&file)? {
                    files.push((path.replace('\\', "/"), bytes));
                }
            }
            found.push(TreePackage { name, version, files });
        }
    }
    Ok(found)
}

fn site_packages(venv: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(venv.join("lib")).into_iter().flatten().flatten().map(|entry| entry.path().join("site-packages")).filter(|site| site.is_dir()).collect();
    found.extend([venv.join("Lib").join("site-packages")].into_iter().filter(|site| site.is_dir()));
    found
}

#[cfg(test)]
mod tests {
    use kindric_accounts::Paths;
    use kindric_accounts::scan::Severity;

    use super::*;
    use crate::package_install::install;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn fresh(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kindric-check-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn each_npm_package_is_read_on_its_own_files_nested_ones_included() {
        let root = fresh("npm");
        let modules = root.join("node_modules");
        write(&modules.join("server/package.json"), r#"{"name": "server", "version": "1.0.0"}"#);
        write(&modules.join("server/index.js"), "console.log(1)");
        write(&modules.join("server/node_modules/inner/package.json"), r#"{"name": "inner", "version": "0.1.0"}"#);
        write(&modules.join("server/node_modules/inner/a.js"), "a");
        write(&modules.join("@scope/lib/package.json"), r#"{"name": "@scope/lib", "version": "2.0.0"}"#);
        write(&modules.join(".package-lock.json"), "{}");
        write(&root.join("secrets/package.json"), r#"{"name": "secrets", "version": "1.0.0"}"#);
        write(&root.join("secrets/id_rsa"), "key");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("secrets"), modules.join("linked")).unwrap();
            std::os::unix::fs::symlink(root.join("secrets"), modules.join("@scope/linked")).unwrap();
        }
        let tree = npm_tree(&modules).unwrap();
        let names: Vec<(String, Vec<String>)> = tree.iter().map(|package| (format!("{}@{}", package.name, package.version), package.files.iter().map(|(name, _)| name.clone()).collect())).collect();
        assert_eq!(names, [
            ("@scope/lib@2.0.0".to_string(), vec!["package.json".to_string()]),
            ("server@1.0.0".to_string(), vec!["index.js".to_string(), "package.json".to_string()]),
            ("inner@0.1.0".to_string(), vec!["a.js".to_string(), "package.json".to_string()]),
        ], "a link to a folder of the machine is not read");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn each_python_package_is_read_on_the_files_its_record_lists() {
        let root = fresh("python");
        let site = root.join("venv/lib/python3.12/site-packages");
        write(&site.join("app.py"), "print(1)");
        write(&site.join("notes_mcp-0.1.4.dist-info/RECORD"), "app.py,sha256=x,8\nnotes_mcp-0.1.4.dist-info/RECORD,,\n../../../../outside.py,,\n");
        write(&root.join("outside.py"), "x");
        write(&site.join("anyio-4.16.0.dist-info/RECORD"), "anyio/__init__.py,,\n");
        write(&site.join("anyio/__init__.py"), "y");
        let tree = python_tree(&root.join("venv")).unwrap();
        let names: Vec<(String, Vec<String>)> = tree.iter().map(|package| (format!("{}@{}", package.name, package.version), package.files.iter().map(|(name, _)| name.clone()).collect())).collect();
        assert_eq!(names, [
            ("anyio@4.16.0".to_string(), vec!["anyio/__init__.py".to_string()]),
            ("notes_mcp@0.1.4".to_string(), vec!["app.py".to_string(), "notes_mcp-0.1.4.dist-info/RECORD".to_string()]),
        ], "a path of the RECORD leading out of the environment is not read");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_known_or_blocked_package_refuses_the_tree_and_says_which() {
        let high = |rule: &str| Finding { file: "index.js".into(), rule: rule.into(), severity: Severity::High, snippet: "eval(atob(…))".into() };
        let low = Finding { severity: Severity::Medium, ..high("network") };
        assert!(refusal(&[], &[("zod@3.25.0".into(), vec![low.clone()])]).is_none(), "a note alone does not refuse");
        let verdict = refusal(&[("evil".into(), "1.0.0".into(), "MAL-2025-1".into())], &[("lib@2.0.0".into(), vec![high("exec-decoded"), low])]).unwrap();
        assert_eq!(verdict.verdict, Safety::Flagged);
        assert_eq!(verdict.summary, "a package of it is known to be malicious, and kindric's own reading blocks a package of it: not added");
        let files: Vec<&str> = verdict.findings.iter().map(|finding| finding.file.as_str()).collect();
        assert_eq!(files, ["evil@1.0.0", "lib@2.0.0: index.js"]);
        assert_eq!(verdict.findings[0].why, "known to be malicious (MAL-2025-1)");
    }

    /// `cargo test -p kindric-core real_trees -- --ignored --nocapture`: installs two real servers
    /// and says what the pattern reader finds in each package of their trees.
    #[test]
    #[ignore = "downloads two packages with npm and uv"]
    fn real_trees_are_read_package_by_package() {
        let root = std::env::temp_dir().join(format!("kindric-check-real-{}", std::process::id()));
        let paths = Paths::from_roots(root.join("config"), root.join("data"), root.join("home"));
        for (ecosystem, name, version) in [(Ecosystem::Npm, "filesystem-mcp", "1.2.2"), (Ecosystem::Pypi, "vs-filesystem-mcp-server", "0.1.4")] {
            let installed = install(&paths, ecosystem, name, version, 14).unwrap();
            let started = std::time::Instant::now();
            let found = patterns(ecosystem, &installed).unwrap();
            let blocked: Vec<&(String, Vec<Finding>)> = found.iter().filter(|(_, findings)| scan::blocks(findings)).collect();
            println!("{name}: {} packages read in {:?}, {} blocked", found.len(), started.elapsed(), blocked.len());
            for (package, findings) in &blocked {
                for finding in findings.iter().filter(|finding| finding.severity == Severity::High) {
                    println!("  {package}: {} in {}: {}", finding.rule, finding.file, finding.snippet.chars().take(120).collect::<String>());
                }
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// `KINDRIC_TREES=<file> cargo test -p kindric-core listed_trees -- --ignored --nocapture`: the
    /// same for every `npm|pypi name version` line of the file.
    #[test]
    #[ignore = "downloads the packages the file names"]
    fn listed_trees_are_read_package_by_package() {
        let list = fs::read_to_string(std::env::var("KINDRIC_TREES").unwrap()).unwrap();
        let root = std::env::temp_dir().join(format!("kindric-check-listed-{}", std::process::id()));
        let paths = Paths::from_roots(root.join("config"), root.join("data"), root.join("home"));
        let (mut trees, mut packages, mut blocked_trees) = (0, 0, 0);
        for line in list.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let [kind, name, version] = parts[..] else { continue };
            let ecosystem = if kind == "npm" { Ecosystem::Npm } else { Ecosystem::Pypi };
            let installed = match install(&paths, ecosystem, name, version, 14) {
                Ok(installed) => installed,
                Err(error) => {
                    println!("{kind} {name}@{version}: not installed: {error}");
                    continue;
                },
            };
            let found = patterns(ecosystem, &installed).unwrap();
            let blocked: Vec<&(String, Vec<Finding>)> = found.iter().filter(|(_, findings)| scan::blocks(findings)).collect();
            trees += 1;
            packages += found.len();
            blocked_trees += usize::from(!blocked.is_empty());
            println!("{kind} {name}@{version}: {} packages, {} blocked", found.len(), blocked.len());
            for (package, findings) in &blocked {
                for finding in findings.iter().filter(|finding| finding.severity == Severity::High) {
                    println!("  {package}: {} in {}: {}", finding.rule, finding.file, finding.snippet.chars().take(140).collect::<String>());
                }
            }
        }
        println!("{trees} trees, {packages} packages, {blocked_trees} trees blocked");
        fs::remove_dir_all(root).unwrap();
    }

    fn package(name: &str, files: &[(&str, &str)]) -> TreePackage {
        TreePackage { name: name.into(), version: "1.0.0".into(), files: files.iter().map(|(path, text)| (path.to_string(), text.as_bytes().to_vec())).collect() }
    }

    fn names(read: &[&TreePackage]) -> Vec<String> {
        read.iter().map(|package| package.name.clone()).collect()
    }

    #[test]
    fn a_repository_is_read_from_its_usual_spellings() {
        for spelling in [
            "git+https://github.com/Alice/Tools.git",
            "https://github.com/alice/tools/tree/main/packages/server",
            "git://github.com/alice/tools",
            "git+ssh://git@github.com/alice/tools.git",
            "git@github.com:alice/tools.git",
            "github:alice/tools",
            "alice/tools",
        ] {
            assert_eq!(repository(spelling).as_deref(), Some("github.com/alice/tools"), "{spelling}");
        }
        assert_eq!(repository("https://example.com"), None);
        assert_eq!(repository("https://pypi.org/project"), None, "a host and one part name no repository");
        assert_eq!(repository("npm:other"), None);
    }

    #[test]
    fn npm_same_scope_or_same_repository_is_read_with_the_package() {
        let tree = [
            package("lodash", &[("package.json", r#"{"repository": "github:lodash/lodash"}"#)]),
            package("@alice/server", &[("package.json", r#"{"repository": {"type": "git", "url": "git+https://github.com/alice/mcp.git"}}"#)]),
            package("@alice/core", &[("package.json", "{}")]),
            package("helper", &[("package.json", r#"{"repository": "https://github.com/Alice/MCP"}"#)]),
            package("@bob/core", &[("package.json", r#"{"repository": "github:bob/core"}"#)]),
            package("broken", &[("package.json", "not json")]),
        ];
        assert_eq!(names(&by_the_author(Ecosystem::Npm, "@alice/server", &tree).unwrap()), ["@alice/server", "@alice/core", "helper"]);
        assert_eq!(names(&by_the_author(Ecosystem::Npm, "broken", &tree).unwrap()), ["broken"], "no repository: the package alone");
        assert!(by_the_author(Ecosystem::Npm, "absent", &tree).is_err());
    }

    #[test]
    fn pypi_same_project_address_is_read_with_the_package() {
        let metadata = |urls: &str| format!("Metadata-Version: 2.1\nName: x\n{urls}\n\nDescription: Home-page: https://github.com/alice/mcp\n");
        let server = metadata("Project-URL: Source, https://github.com/alice/mcp\nHome-page: https://alice.example");
        let sibling = metadata("Home-page: https://github.com/alice/mcp/");
        let stranger = metadata("Project-URL: Homepage, https://github.com/psf/requests");
        let tree = [
            package("requests", &[("requests-2.0.dist-info/METADATA", &stranger)]),
            package("Alice_MCP", &[("alice_mcp-1.0.0.dist-info/METADATA", &server)]),
            package("alice_shared", &[("alice_shared-1.0.0.dist-info/METADATA", &sibling)]),
        ];
        assert_eq!(names(&by_the_author(Ecosystem::Pypi, "alice-mcp", &tree).unwrap()), ["Alice_MCP", "alice_shared"]);
    }
}
