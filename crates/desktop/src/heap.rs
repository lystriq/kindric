//! Gives back the memory the window freed, on Linux with glibc.
//!
//! glibc keeps what a program frees for later use, in separate heaps shared out between its threads,
//! up to eight for each processor. The statistics read every transcript, on whichever thread is free:
//! tens of megabytes then stayed in the window until it was closed. Elsewhere nothing is done.
//!
//! `MALLOC_TRIM_THRESHOLD_`, which `page_env` sets for the page, is not set here: with it the window
//! took 26 % of a processor instead of 11 % (measured).

/// The two functions of glibc used here, declared as in its `malloc.h`.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod glibc {
    use std::ffi::c_int;

    pub const M_ARENA_MAX: c_int = -8;

    unsafe extern "C" {
        pub fn mallopt(param: c_int, value: c_int) -> c_int;
        pub fn malloc_trim(pad: usize) -> c_int;
    }
}

/// The number of heaps to ask for: none when the user chose one, which glibc read by itself.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn heaps(chosen: Option<std::ffi::OsString>) -> Option<std::ffi::c_int> {
    chosen.is_none().then_some(2)
}

/// Two heaps for the whole window, unless the user chose a number with `MALLOC_ARENA_MAX`. Called
/// before any thread starts, as heaps already made stay, and before `page_env` sets that variable
/// for the page.
pub fn limit() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    if let Some(heaps) = heaps(std::env::var_os("MALLOC_ARENA_MAX")) {
        // SAFETY: mallopt only takes two numbers. A refusal leaves glibc's own limit.
        unsafe { glibc::mallopt(glibc::M_ARENA_MAX, heaps) };
    }
}

/// Does `work`, which reads a lot at once, then gives back the memory it freed. Older versions of
/// glibc (seen with 2.41, not with 2.44) keep what is free at the end of the second heap.
pub fn give_back_after<T>(work: impl FnOnce() -> T) -> T {
    let done = work();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim takes glibc's own locks, and only gives back memory already freed.
    unsafe {
        glibc::malloc_trim(0);
    }
    done
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::process::Command;
    use std::sync::Barrier;

    /// Set in the process that runs one test alone.
    const ALONE: &str = "KINDRIC_TEST_ALONE";

    /// Whether this process runs the test `name` alone. If not, starts one that does: the heaps
    /// belong to the whole process, which the other tests use at the same time.
    fn alone(name: &str) -> bool {
        if std::env::var_os(ALONE).is_some() {
            return true;
        }
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", &format!("heap::tests::{name}"), "--nocapture"]).env(ALONE, "1");
        command.env_remove("GLIBC_TUNABLES").env_remove("MALLOC_ARENA_MAX").env_remove("MALLOC_TRIM_THRESHOLD_");
        let output = command.output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&output.stderr));
        false
    }

    /// The memory of this process that is really held, in MB.
    fn held() -> usize {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find(|line| line.starts_with("RssAnon:")).unwrap();
        line.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() / 1024
    }

    /// Fills 64 MB with small blocks and frees all but one in 64, which keep the heap from shrinking
    /// by itself.
    fn fill_and_free() -> Vec<Vec<u8>> {
        let blocks: Vec<Vec<u8>> = (0..64 * 1024).map(|_| vec![1; 1000]).collect();
        blocks.into_iter().step_by(64).collect()
    }

    /// In how many heaps eight threads running together get their memory: a thread's heap starts at
    /// a multiple of 64 MB.
    fn heaps_of_eight_threads() -> usize {
        let together = Barrier::new(8);
        let heaps: HashSet<usize> = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        let block = vec![1u8; 1000];
                        together.wait();
                        block.as_ptr() as usize >> 26
                    })
                })
                .collect();
            threads.into_iter().map(|thread| thread.join().unwrap()).collect()
        });
        heaps.len()
    }

    #[test]
    fn the_memory_freed_by_the_work_is_given_back() {
        if !alone("the_memory_freed_by_the_work_is_given_back") {
            return;
        }
        let before = held();
        let first = fill_and_free();
        let kept = held() - before;
        assert!(kept > 48, "glibc gave the memory back by itself, this test shows nothing: {kept} MB kept");
        let second = give_back_after(fill_and_free);
        let kept = held().saturating_sub(before);
        assert!(kept < 24, "{kept} MB kept");
        assert_eq!(first.len() + second.len(), 2 * 1024);
    }

    #[test]
    fn the_threads_share_two_heaps() {
        if alone("the_threads_share_two_heaps") {
            limit();
            let heaps = heaps_of_eight_threads();
            assert!(heaps <= 2, "{heaps} heaps");
        }
    }

    #[test]
    fn the_number_of_heaps_the_user_chose_is_kept() {
        assert_eq!(heaps(Some("6".into())), None);
        assert_eq!(heaps(None), Some(2));
    }
}
