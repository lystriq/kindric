//! Running a program that must not hold its caller for ever: `claude`, `gh`, whatever may wait on
//! the network or on a lock.

use std::io::{self, Read};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

/// Between two looks at a program that closed its output and has not ended yet.
const LOOK: Duration = Duration::from_millis(1);

/// What `command` wrote and how it ended, as `Command::output` gives it, without input. After
/// `limit` it is ended, and that is an error of kind `TimedOut`.
pub fn output(command: &mut Command, limit: Duration) -> io::Result<Output> {
    let until = Instant::now() + limit;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read while it runs: a full pipe would stop it.
    let stdout = read_all(child.stdout.take());
    let stderr = read_all(child.stderr.take());
    // The end of its output comes with its own end: waiting for it first loses no time.
    let written = rest(&stdout, until).zip(rest(&stderr, until));
    let ended = match written {
        Some((stdout, stderr)) => wait(&mut child, until)?.map(|status| Output { status, stdout, stderr }),
        None => None,
    };
    ended.ok_or_else(|| {
        let _ = child.kill();
        let _ = child.wait();
        let program = command.get_program().to_string_lossy();
        io::Error::new(io::ErrorKind::TimedOut, format!("{program} did not answer within {} s", limit.as_secs()))
    })
}

fn wait(child: &mut Child, until: Instant) -> io::Result<Option<ExitStatus>> {
    loop {
        let status = child.try_wait()?;
        if status.is_some() || Instant::now() >= until {
            return Ok(status);
        }
        thread::sleep(LOOK);
    }
}

/// The thread is left behind when a program started by the one ended keeps the pipe open.
fn read_all(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (sender, read) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });
    read
}

fn rest(read: &Receiver<Vec<u8>>, until: Instant) -> Option<Vec<u8>> {
    read.recv_timeout(until.saturating_duration_since(Instant::now())).ok()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn the_output_and_the_end_come_back_whole() {
        let done = output(&mut sh("head -c 300000 /dev/zero; echo oops >&2; exit 3"), Duration::from_secs(10)).unwrap();
        assert_eq!((done.stdout.len(), done.stderr.as_slice(), done.status.code()), (300_000, b"oops\n".as_slice(), Some(3)));
    }

    #[test]
    fn a_program_that_does_not_end_is_ended() {
        for script in ["exec sleep 30", "sleep 30 & exit 0", "exec sleep 30 >&- 2>&-"] {
            let started = Instant::now();
            let error = output(&mut sh(script), Duration::from_millis(200)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{script}");
            assert!(started.elapsed() < Duration::from_secs(5), "{script}");
        }
    }

    #[test]
    fn a_missing_program_is_said_missing() {
        let error = output(&mut Command::new("kindric-no-such-program"), Duration::from_secs(1)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
