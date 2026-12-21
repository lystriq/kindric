//! Adding a server of the registry that runs from a package (decisions 637, 652, 661, 860): the
//! package is installed frozen and old enough, every package of its tree is checked against the
//! known malicious ones and through the pattern reader. Nothing found puts its command in the
//! project, something doubtful in it or in its packages by the same author asks the user first,
//! something grave refuses it. Nothing of it runs before that.

use std::io;

use kindric_accounts::Paths;
use kindric_accounts::added_servers::{self, Origin};
use kindric_accounts::marketplace::{self, Verdict};
use kindric_accounts::mcp_http::fingerprint;
use kindric_accounts::scan::Finding;
use serde_json::{Map, Value, json};

use crate::away::now;
use crate::known_malware::{self, Ecosystem};
use crate::marketplace::PatternFinding;
use crate::package_check::{self, TreePackage};
use crate::package_install::{self, Installed};
use crate::registry::{Kind, RegistryServer};
use crate::registry_add::{ServerAddResult, key_in};

/// Every package of the tree at least this old (decision 652).
const AGE_DAYS: u32 = 14;

/// The age asked of a package that names no repository, or that the pattern reader noted
/// something in (decision 662).
const SUSPECT_AGE_DAYS: u32 = 90;

/// How a session starts the server, from the registry's entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub ecosystem: Ecosystem,
    pub identifier: String,
    pub version: String,
    /// The words after the program, as the publisher gave them.
    pub args: Vec<String>,
    /// The variables the publisher gave a value to.
    pub env: Map<String, Value>,
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

fn library(error: kindric_accounts::Error) -> io::Error {
    other(error.to_string())
}

/// What kindric can start of `server`: an npm or PyPI package speaking over its standard input
/// and output, with nothing to fill on its command line and no setting it requires without a
/// value. Why not, otherwise, in a few words.
pub fn package_to_add(server: &RegistryServer) -> Result<Launch, String> {
    let (ecosystem, registry) = match server.kind {
        Kind::Npm => (Ecosystem::Npm, "npm"),
        Kind::Pypi => (Ecosystem::Pypi, "pypi"),
        _ => return Err("it is not an npm or PyPI package".into()),
    };
    let package = server.packages.iter().find(|package| package.registry == registry).ok_or("it is not an npm or PyPI package")?;
    if package.transport != "stdio" {
        return Err(format!("it opens its own {} port, which kindric does not start", package.transport));
    }
    let version = package.version.clone().ok_or("its entry gives no version of the package")?;
    let mut args = Vec::new();
    for argument in &package.arguments {
        match (argument.complete, argument.required) {
            (true, _) => args.extend(argument.words.iter().cloned()),
            (false, true) => return Err(format!("it needs {} on its command line", argument.text)),
            (false, false) => {},
        }
    }
    let mut env = Map::new();
    for setting in &package.env {
        match setting.value.as_deref() {
            Some(value) if !value.contains('{') => {
                env.insert(setting.name.clone(), Value::String(value.to_string()));
            },
            _ if setting.required => return Err(format!("needs a setting: it asks for {}", setting.name)),
            _ => {},
        }
    }
    Ok(Launch { ecosystem, identifier: package.identifier.clone(), version, args, env })
}

/// What a project's file says to start the server: the installed program, then the publisher's
/// words.
fn config_of(installed: &Installed, launch: &Launch) -> io::Result<Value> {
    let (program, rest) = installed.command.split_first().ok_or_else(|| other("the installed package names no program"))?;
    let args: Vec<&String> = rest.iter().chain(&launch.args).collect();
    let mut config = json!({ "type": "stdio", "command": program, "args": args });
    if !launch.env.is_empty() {
        config["env"] = Value::Object(launch.env.clone());
    }
    Ok(config)
}

/// The findings of the pattern reader as the page shows them, each file named with its package.
fn flat(patterns: &[(String, Vec<Finding>)]) -> Vec<PatternFinding> {
    patterns.iter().flat_map(|(package, found)| found.iter().map(move |finding| PatternFinding { file: format!("{package}: {}", finding.file), ..finding.clone() })).collect()
}

/// The findings in the packages `read`, the author's own: what makes the package wait longer, and
/// what the user is asked about.
fn noted(patterns: &[(String, Vec<Finding>)], read: &[&TreePackage]) -> Vec<Finding> {
    let names: Vec<String> = read.iter().map(|package| format!("{}@{}", package.name, package.version)).collect();
    patterns.iter().filter(|(package, _)| names.contains(package)).flat_map(|(package, found)| found.iter().map(move |finding| Finding { file: format!("{package}/{}", finding.file), ..finding.clone() })).collect()
}

fn result(name: String, verdict: Verdict, patterns: Vec<PatternFinding>, installed: bool) -> ServerAddResult {
    ServerAddResult {
        accept: if installed { None } else { verdict.accept_code() },
        verdict,
        name,
        tools: Vec::new(),
        prompts: Vec::new(),
        resources: Vec::new(),
        installed,
        patterns,
        signed_in: false,
    }
}

/// Installs `server`'s package, checks it and puts it in the project `zone`, or in all sessions
/// when it is none, unless something was found: grave, it is refused; doubtful, it is added only
/// when `accepted` is the code of exactly these findings.
pub fn add(paths: &Paths, zone: Option<&str>, server: &RegistryServer, accepted: Option<&str>) -> io::Result<ServerAddResult> {
    let launch = package_to_add(server).map_err(|why| other(format!("{} cannot be added: {why}", server.name)))?;
    let key = key_in(paths, zone, &server.name)?;
    added_servers::check(paths, zone, &key, &server.name).map_err(library)?;
    let index = known_malware::current(paths).map_err(|error| other(format!("the list of known malicious packages is not at hand: {error}")))?;
    let mut age = if server.repository.is_some() { AGE_DAYS } else { SUSPECT_AGE_DAYS };
    loop {
        let installed = package_install::install(paths, launch.ecosystem, &launch.identifier, &launch.version, age)?;
        let tree = package_check::tree(launch.ecosystem, &installed)?;
        let patterns = package_check::patterns_of(&tree)?;
        let known = package_check::known(&index, launch.ecosystem, &installed);
        if let Some(verdict) = package_check::refusal(&known, &patterns) {
            return Ok(result(key, verdict, flat(&patterns), false));
        }
        let notes = noted(&patterns, &package_check::by_the_author(launch.ecosystem, &launch.identifier, &tree)?);
        if !notes.is_empty() && age < SUSPECT_AGE_DAYS {
            age = SUSPECT_AGE_DAYS;
            continue;
        }
        let verdict = marketplace::verdict_on(&notes);
        let allowed = verdict.allows(accepted);
        if allowed {
            let packages: Vec<String> = installed.packages.iter().map(|(name, version)| format!("{name}@{version}")).collect();
            let origin = Origin { registry: server.name.clone(), version: server.version.clone(), reviewed_at: now(), answer: fingerprint(&packages.join("\n")), listed: String::new(), changed: None };
            added_servers::add(paths, zone, &key, config_of(&installed, &launch)?, origin).map_err(library)?;
        }
        return Ok(result(key, verdict, flat(&patterns), allowed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::{Argument, Namespace, Package, Setting};

    fn server(packages: Vec<Package>) -> RegistryServer {
        let kind = if packages.iter().any(|package| package.registry == "npm") { Kind::Npm } else { Kind::Pypi };
        RegistryServer {
            name: "io.github.alice/weather".into(),
            title: None,
            description: String::new(),
            version: "1.0.0".into(),
            website: None,
            repository: Some("https://github.com/alice/weather".into()),
            namespace: Namespace::Github,
            kind,
            remotes: Vec::new(),
            packages,
            published_at: None,
        }
    }

    fn package(registry: &str, arguments: Vec<Argument>, env: Vec<Setting>) -> Package {
        Package { registry: registry.into(), identifier: "weather-mcp".into(), version: Some("2.0.0".into()), transport: "stdio".into(), arguments, env }
    }

    fn argument(words: &[&str], complete: bool, required: bool) -> Argument {
        Argument { text: words.join(" "), complete, required, words: words.iter().map(|word| word.to_string()).collect() }
    }

    fn setting(name: &str, required: bool, value: Option<&str>) -> Setting {
        Setting { name: name.into(), description: None, required, secret: false, value: value.map(str::to_string) }
    }

    #[test]
    fn a_package_is_started_with_the_publisher_values_only() {
        let arguments = vec![argument(&["--units", "metric"], true, false), argument(&["<city>"], false, false), argument(&["stdio"], true, true)];
        let env = vec![setting("LOG", false, Some("warn")), setting("TOKEN", false, None), setting("URL", false, Some("https://{host}"))];
        let launch = package_to_add(&server(vec![package("pypi", arguments, env)])).unwrap();
        assert_eq!((launch.ecosystem, launch.identifier.as_str(), launch.version.as_str()), (Ecosystem::Pypi, "weather-mcp", "2.0.0"));
        assert_eq!(launch.args, ["--units", "metric", "stdio"], "an optional argument without a value is left out");
        assert_eq!(Value::Object(launch.env.clone()), json!({ "LOG": "warn" }));
        let installed = Installed { dir: "/d".into(), command: vec!["node".into(), "/d/main.js".into()], packages: Vec::new() };
        assert_eq!(config_of(&installed, &launch).unwrap(), json!({ "type": "stdio", "command": "node", "args": ["/d/main.js", "--units", "metric", "stdio"], "env": { "LOG": "warn" } }));
    }

    #[test]
    fn what_kindric_cannot_start_is_refused_with_why() {
        let needs_city = package("npm", vec![argument(&["<city>"], false, true)], Vec::new());
        assert_eq!(package_to_add(&server(vec![needs_city])).unwrap_err(), "it needs <city> on its command line");
        let needs_key = package("npm", Vec::new(), vec![setting("API_KEY", true, None)]);
        assert_eq!(package_to_add(&server(vec![needs_key])).unwrap_err(), "needs a setting: it asks for API_KEY");
        let templated = package("npm", Vec::new(), vec![setting("URL", true, Some("https://{host}"))]);
        assert!(package_to_add(&server(vec![templated])).is_err());
        let http = Package { transport: "streamable-http".into(), ..package("npm", Vec::new(), Vec::new()) };
        assert_eq!(package_to_add(&server(vec![http])).unwrap_err(), "it opens its own streamable-http port, which kindric does not start");
        let unversioned = Package { version: None, ..package("npm", Vec::new(), Vec::new()) };
        assert!(package_to_add(&server(vec![unversioned])).is_err());
        let remote = RegistryServer { kind: Kind::Remote, ..server(Vec::new()) };
        assert!(package_to_add(&remote).is_err());
    }

    /// `cargo test -p kindric-core real_package -- --ignored --nocapture`:
    /// adds a real PyPI server of the registry to the project `kindric` of a configuration of its
    /// own, with a data folder of its own: installed and checked.
    #[test]
    #[ignore = "installs a real package and fetches the list of malicious packages"]
    fn real_package_is_installed_checked_and_added() {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap();
        let root = std::env::temp_dir().join(format!("kindric-package-real-{}", std::process::id()));
        let paths = Paths::from_roots(root.join("config"), root.join("data"), home);
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        let started = std::time::Instant::now();
        let result = crate::registry_add::add(&paths, Some("kindric"), "io.github.Oncorporation/filesystem-server", "0.1.4", None).unwrap();
        println!("{:?}\n{}", started.elapsed(), serde_json::to_string_pretty(&result).unwrap());
        if result.installed {
            let (servers, warnings) = kindric_accounts::projects::zone_servers(&paths, "kindric");
            println!("{}", serde_json::to_string_pretty(&servers[&result.name]).unwrap());
            assert!(warnings.is_empty(), "{warnings:?}");
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_findings_in_the_author_s_packages_make_the_package_wait() {
        let finding = |file: &str| Finding { file: file.into(), rule: "network".into(), severity: kindric_accounts::scan::Severity::Medium, snippet: String::new() };
        let patterns = vec![("weather-mcp@2.0.0".to_string(), vec![finding("main.js")]), ("lodash@4.0.0".to_string(), vec![finding("x.js")])];
        let asked = TreePackage { name: "weather-mcp".into(), version: "2.0.0".into(), files: Vec::new() };
        let lodash = TreePackage { name: "lodash".into(), version: "4.0.0".into(), files: Vec::new() };
        assert_eq!(noted(&patterns, &[&asked]).iter().map(|finding| finding.file.as_str()).collect::<Vec<_>>(), ["weather-mcp@2.0.0/main.js"]);
        assert!(noted(&patterns, &[&lodash]).iter().all(|finding| finding.file.starts_with("lodash@4.0.0/")));
        assert_eq!(flat(&patterns)[1].file, "lodash@4.0.0: x.js");
    }
}
