//! What kindric's window sets in its own environment for the process that draws its page, and for
//! no other program it starts.
//!
//! On Linux, WebKit draws the page in a process of its own, which inherits the window's environment.
//! glibc keeps what that process frees for later use: after the atlas or a list of images, about a
//! hundred megabytes stay in it while nothing shows them. Two variables have them given back.

use std::process::Command;

/// Holds the names of the variables the window set, so that only those are removed: one the user set
/// goes on to every program.
const MARK: &str = "KINDRIC_PAGE_ENV";

/// Memory freed at the end of a heap goes back to the system from 128 KiB on. That is glibc's own
/// value, until it raises it as large blocks are freed: set, it stays there.
#[cfg(any(target_os = "linux", test))]
const TRIM: (&str, &str) = ("MALLOC_TRIM_THRESHOLD_", "131072");
/// Two heaps, not eight for each processor: each one keeps its own free memory.
#[cfg(any(target_os = "linux", test))]
const HEAPS: (&str, &str) = ("MALLOC_ARENA_MAX", "2");

/// The variables to set for the page, the mark included; `current` reads the environment. Those the
/// user set are left as they are.
#[cfg(any(target_os = "linux", test))]
fn for_page(current: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<(&'static str, String)> {
    let chosen: Vec<(&str, &str)> = [TRIM, HEAPS].into_iter().filter(|(name, _)| current(name).is_none()).collect();
    if chosen.is_empty() {
        return Vec::new();
    }
    let names: Vec<&str> = chosen.iter().map(|(name, _)| *name).collect();
    let mark = (MARK, names.join(" "));
    chosen.into_iter().map(|(name, value)| (name, value.to_string())).chain([mark]).collect()
}

/// Sets them in this process, for the page it opens next.
///
/// # Safety
///
/// No other thread may run yet: one that reads the environment meanwhile could read freed memory.
#[cfg(target_os = "linux")]
pub unsafe fn set_for_page() {
    for (name, value) in for_page(|name| std::env::var_os(name)) {
        // SAFETY: the caller is the only thread.
        unsafe { std::env::set_var(name, value) };
    }
}

/// The names in `mark`, and the mark itself.
fn marked(mark: Option<&str>) -> Vec<String> {
    let Some(mark) = mark else { return Vec::new() };
    mark.split_whitespace().chain([MARK]).map(String::from).collect()
}

/// The variables of this process meant for the page only, which a program it starts must not get.
pub fn page_only() -> Vec<String> {
    marked(std::env::var(MARK).ok().as_deref())
}

/// Starts `command` without them.
pub fn keep_from(command: &mut Command) -> &mut Command {
    for name in page_only() {
        command.env_remove(name);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_gets_both_variables_and_their_names_are_marked() {
        let set = for_page(|_| None);
        assert_eq!(set, [(TRIM.0, TRIM.1.to_string()), (HEAPS.0, HEAPS.1.to_string()), (MARK, format!("{} {}", TRIM.0, HEAPS.0))]);
        assert_eq!(marked(Some(&set[2].1)), [TRIM.0, HEAPS.0, MARK]);
    }

    #[test]
    fn a_variable_of_the_user_is_neither_changed_nor_marked() {
        let set = for_page(|name| (name == HEAPS.0).then(|| "8".into()));
        assert_eq!(set, [(TRIM.0, TRIM.1.to_string()), (MARK, TRIM.0.to_string())]);
        assert!(for_page(|_| Some("1".into())).is_empty());
    }

    #[test]
    fn nothing_is_removed_when_the_window_set_nothing() {
        assert!(marked(None).is_empty());
    }
}
