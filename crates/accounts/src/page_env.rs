//! What kindric's window sets in its own environment for the process that draws its page, and for
//! no other program it starts.
//!
//! On Linux, WebKit draws the page in a process of its own, which inherits the window's environment.
//! glibc keeps what that process frees for later use: after the atlas or a list of images, about a
//! hundred megabytes stay in it while nothing shows them. Two variables have them given back. A
//! third keeps the page's JavaScript from waking a thread per processor, up to eight, to collect a
//! small heap, and a fourth has that heap collected whole before it is several times what is used.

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
/// Two threads mark what the page's JavaScript still uses, not eight. A terminal that writes has the
/// heap collected several times a second, and it is small: waking the others cost more than they
/// did, about 3 % of a processor for one session at work. With one thread alone, fast output showed
/// longer pauses and the atlas kept more memory.
#[cfg(any(target_os = "linux", test))]
const MARKERS: (&str, &str) = ("JSC_numberOfGCMarkers", "2");
/// How much larger the page's JavaScript heap may get, over WebKit's own growth, before it is
/// collected whole: not at all. With WebKit's value, 3, it reaches about four times what it held,
/// the canvases counted in: what the atlas leaves behind, about 17 MB each time it is opened, was
/// never collected, and up to 250 MB more came and went. Even 0.5 changed nothing.
#[cfg(any(target_os = "linux", test))]
const GROWTH: (&str, &str) = ("JSC_heapGrowthMaxIncrease", "0");

/// The variables to set for the page, the mark included; `current` reads the environment. Those the
/// user set are left as they are.
#[cfg(any(target_os = "linux", test))]
fn for_page(current: impl Fn(&str) -> Option<std::ffi::OsString>) -> Vec<(&'static str, String)> {
    let chosen: Vec<(&str, &str)> = [TRIM, HEAPS, MARKERS, GROWTH].into_iter().filter(|(name, _)| current(name).is_none()).collect();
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

    fn set(name_and_value: (&'static str, &str)) -> (&'static str, String) {
        (name_and_value.0, name_and_value.1.to_string())
    }

    #[test]
    fn the_page_gets_every_variable_and_their_names_are_marked() {
        let names = format!("{} {} {} {}", TRIM.0, HEAPS.0, MARKERS.0, GROWTH.0);
        assert_eq!(for_page(|_| None), [set(TRIM), set(HEAPS), set(MARKERS), set(GROWTH), (MARK, names.clone())]);
        assert_eq!(marked(Some(&names)), [TRIM.0, HEAPS.0, MARKERS.0, GROWTH.0, MARK]);
    }

    #[test]
    fn a_variable_of_the_user_is_neither_changed_nor_marked() {
        let found = for_page(|name| (name == HEAPS.0).then(|| "8".into()));
        assert_eq!(found, [set(TRIM), set(MARKERS), set(GROWTH), (MARK, format!("{} {} {}", TRIM.0, MARKERS.0, GROWTH.0))]);
        assert!(for_page(|_| Some("1".into())).is_empty());
    }

    #[test]
    fn nothing_is_removed_when_the_window_set_nothing() {
        assert!(marked(None).is_empty());
    }
}
