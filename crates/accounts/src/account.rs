//! Creating and removing accounts.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use crate::agent::{self, Agent};
use crate::codex;
use crate::error::{Error, Result, fail};
use crate::files;
use crate::groups;
use crate::opencode;
use crate::paths::Paths;
use crate::provider::{self, Provider};
use crate::registry;
use crate::shared;
use crate::status;

pub struct Created {
    pub dir: PathBuf,
    pub warnings: Vec<String>,
}

/// Creates the account directory (700), links the shared configuration and adds the
/// name to the list. An existing directory of the same name is reused, as in 1.x.
pub fn add(paths: &Paths, name: &str) -> Result<Created> {
    add_with(paths, name, None)
}

/// `add`, and with `provider` the account's requests go to that provider instead of a Claude
/// subscription. The provider is written before the name is listed: a listed account is complete.
pub fn add_with(paths: &Paths, name: &str, provider: Option<&Provider>) -> Result<Created> {
    check_new_name(paths, name)?;
    let dir = create_dir(paths, name)?;
    let warnings = shared::link_shared(&paths.shared_root, &dir)?;
    if let Some(provider) = provider {
        provider::write(&dir, provider)?;
    }
    register(paths, name, warnings, dir)
}

/// A Codex account (since 2.3.0): its directory is its `CODEX_HOME`, sharing `AGENTS.md`,
/// skills and prompts with `~/.codex`. Refused when the socket of its daemon would not fit the
/// system's limit, which would leave its sessions out of reach.
pub fn add_codex(paths: &Paths, name: &str) -> Result<Created> {
    check_new_name(paths, name)?;
    codex::check_socket_path(&paths.account_dir(name))?;
    let dir = create_dir(paths, name)?;
    let warnings = match paths.codex_root() {
        Some(codex_root) => shared::link_entries(&codex_root, &dir, &shared::CODEX_SHARED_ENTRIES)?,
        None => Vec::new(),
    };
    agent::write(&dir, Agent::Codex)?;
    register(paths, name, warnings, dir)
}

/// An OpenCode account (since 2.4.0): its directory holds the XDG folders OpenCode runs with,
/// `kindric-shell` and an `opencode.json` that names it, links to what it shares with the user's
/// OpenCode configuration, and a port of its own for its service, which OpenCode writes down.
/// Needs `opencode`, which keeps the port. Refused on Windows for now.
pub fn add_opencode(paths: &Paths, name: &str) -> Result<Created> {
    opencode::check_supported()?;
    check_new_name(paths, name)?;
    let program = opencode::require_opencode()?;
    let port = opencode::free_port(paths)?;
    let dir = create_dir(paths, name)?;
    let warnings = opencode::prepare(paths, &dir)?;
    opencode::set_port(&program, &dir, port)?;
    agent::write(&dir, Agent::OpenCode)?;
    register(paths, name, warnings, dir)
}

/// Lists the account, which completes it, then puts it in the group `all`. Not being in `all`
/// does not undo the account: it is a warning.
fn register(paths: &Paths, name: &str, mut warnings: Vec<String>, dir: PathBuf) -> Result<Created> {
    files::append_line(&paths.registry_file(), name)?;
    if let Err(error) = groups::join_all(paths, name) {
        warnings.push(format!("{name} is not in the group {}: {error}", groups::ALL));
    }
    Ok(Created { dir, warnings })
}

fn check_new_name(paths: &Paths, name: &str) -> Result<()> {
    registry::validate_new_name(name)?;
    if name == registry::DEFAULT_ACCOUNT {
        return fail(format!("'{name}' is reserved for Claude Code's own configuration (~/.claude)"));
    }
    if registry::account_exists(paths, name)? {
        return fail(format!("account already exists: {name}"));
    }
    Ok(())
}

/// The account directory, in 700. An existing directory of the same name is reused, as in 1.x.
fn create_dir(paths: &Paths, name: &str) -> Result<PathBuf> {
    files::create_private_dir(&paths.data_root)?;
    files::create_private_dir(&paths.config_dir)?;
    let dir = paths.account_dir(name);
    if let Err(error) = fs::create_dir(&dir)
        && !dir.is_dir()
    {
        return Err(Error(format!("cannot create {}: {error}", dir.display())));
    }
    files::make_private(&dir)?;
    Ok(dir)
}

/// Removes the name from the account list, from its groups and from the isolated list of 2.x.
pub fn forget(paths: &Paths, name: &str) -> Result<()> {
    registry::require_existing_account(paths, name)?;
    files::remove_line(&paths.registry_file(), name)?;
    groups::forget(paths, name)?;
    files::remove_line(&paths.isolated_file(), name)?;
    Ok(())
}

/// Removes the account and its directory: login, settings and conversations. Refused while sessions
/// run on it, since they would write in the directory again. The name leaves the list first, so
/// that kindric stops asking for the sessions of the account, which makes its directory again.
pub fn forget_and_delete(paths: &Paths, name: &str) -> Result<()> {
    registry::require_existing_account(paths, name)?;
    let dir = paths.account_dir(name);
    let sessions = status::running_sessions(&dir);
    if sessions > 0 {
        return fail(format!("{name} still has {sessions} running session(s): stop them, then delete its folder"));
    }
    forget(paths, name)?;
    delete_dir(paths, name).map_err(|error| {
        Error(format!("{name} is off the list, but {} is not all deleted: {error}. Delete it by hand", dir.display()))
    })
}

/// How long a program asked about the account just before, such as `claude agents`, may still
/// write in its directory.
const LAST_WRITES: Duration = Duration::from_secs(2);
const DELETE_AGAIN: Duration = Duration::from_millis(200);

/// Deletes the directory of an account off the list, and again while the last writes may bring it
/// back. Stops if the account is added again meanwhile.
pub fn delete_dir(paths: &Paths, name: &str) -> Result<()> {
    let dir = paths.account_dir(name);
    let end = Instant::now() + LAST_WRITES;
    loop {
        if registry::account_exists(paths, name)? {
            return Ok(());
        }
        let deleted = match fs::remove_dir_all(&dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
        if Instant::now() >= end {
            return Ok(deleted?);
        }
        thread::sleep(DELETE_AGAIN);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::io::Read;
    use std::process::{Command, Stdio};

    use super::*;
    use crate::files::test_dir;

    /// The count of sessions looks for processes named `claude`: a shell started under that name.
    #[test]
    fn the_directory_of_an_account_with_a_running_session_is_not_deleted() {
        let root = test_dir::fresh("account-delete-running");
        let paths = Paths::from_roots(root.join("config"), root.join("data"), root.join("home").join(".claude"));
        let dir = add(&paths, "work").unwrap().dir;
        let program = root.join("claude");
        std::os::unix::fs::symlink("/bin/sh", &program).unwrap();
        let mut session =
            Command::new(&program).args(["-c", "echo ready; read line"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        // Linux names the process just after `spawn` returns: once it writes, it has its name.
        session.stdout.take().unwrap().read_exact(&mut [0; 6]).unwrap();
        fs::create_dir_all(dir.join("sessions")).unwrap();
        fs::write(dir.join("sessions").join(format!("{}.json", session.id())), "{}").unwrap();

        let refused = forget_and_delete(&paths, "work").map_err(|error| error.to_string());
        let kept = dir.is_dir() && registry::account_exists(&paths, "work").unwrap();
        session.kill().unwrap();
        session.wait().unwrap();
        let error = refused.unwrap_err();
        assert!(error.contains("1 running session"), "{error}");
        assert!(kept, "the account and its directory stay");

        let late = dir.clone();
        let writer = thread::spawn(move || {
            thread::sleep(LAST_WRITES / 4);
            fs::create_dir_all(&late).unwrap();
        });
        forget_and_delete(&paths, "work").unwrap();
        writer.join().unwrap();
        assert!(!dir.exists(), "a directory made again by a last write is deleted too");
        fs::remove_dir_all(root).unwrap();
    }
}
