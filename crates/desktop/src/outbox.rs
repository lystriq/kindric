//! What Rust has for the page, kept until the page takes it. WebKitGTK 2.54 keeps memory for every
//! script of new text it runs, and Tauri 2.12 sends each channel message and each event as such a
//! script: a busy session's output made the page grow by megabytes a minute. The page is only
//! ever told by the same script (`RING`), once until it takes what waits, and takes it by a
//! command, whose answer comes back as a response, not a script.
//!
//! Each take costs the page and this process some work, about ten times a second for a session that
//! writes. The output of a terminal nobody sees waits here and goes at most every `HIDDEN_EVERY`.

use std::collections::HashSet;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The script that tells the page something waits; always the same text, which WebKitGTK keeps
/// once (`collect` in outbox.js).
pub const RING: &str = "window.kindricOutbox && window.kindricOutbox()";

/// How often the output of the terminals nobody sees goes to the page.
pub const HIDDEN_EVERY: Duration = Duration::from_secs(1);

/// Output of a terminal nobody sees goes at once when it reaches this size.
const HIDDEN_MAX: usize = 256 * 1024;

const OUTPUT: u8 = 0;
const SESSIONS: u8 = 1;
const UI: u8 = 2;

#[derive(Default)]
pub struct Outbox {
    waiting: Mutex<Waiting>,
    /// Woken when output of a hidden terminal starts to wait (`wait_for_hidden`).
    held: Condvar,
}

/// What one terminal wrote since the last take.
struct Output {
    /// The number the page gave the terminal.
    terminal: u32,
    bytes: Vec<u8>,
    /// Goes with the next take even if nobody sees the terminal.
    due: bool,
}

#[derive(Default)]
struct Waiting {
    /// At most one per terminal, its bytes in the order written.
    outputs: Vec<Output>,
    /// The terminals nobody sees, as the page last said; any other counts as seen.
    hidden: HashSet<u32>,
    /// The list of sessions as JSON; only the last one matters.
    sessions: Option<String>,
    /// `ui.json` changed: the page reads it again.
    ui: bool,
    /// The page was told and has not taken what waits yet.
    rung: bool,
}

impl Outbox {
    /// Keeps output of the page's terminal `output`; true when the page must be told. Output of a
    /// hidden terminal waits for `release_hidden`, unless there is much of it or its program waits
    /// for an answer.
    pub fn post_output(&self, output: u32, bytes: &[u8]) -> bool {
        let mut waiting = self.waiting();
        let hidden = waiting.hidden.contains(&output);
        let index = match waiting.outputs.iter().position(|kept| kept.terminal == output) {
            Some(index) => index,
            None => {
                waiting.outputs.push(Output { terminal: output, bytes: Vec::new(), due: false });
                waiting.outputs.len() - 1
            },
        };
        let kept = &mut waiting.outputs[index];
        kept.bytes.extend_from_slice(bytes);
        if hidden {
            kept.due |= kept.bytes.len() >= HIDDEN_MAX || asks_terminal(bytes);
            if !kept.due {
                self.held.notify_one();
                return false;
            }
        }
        waiting.ring()
    }

    /// The page's terminals nobody sees, in place of those said before; true when the page must be
    /// told: one that shows again has output waiting.
    pub fn hide(&self, terminals: Vec<u32>) -> bool {
        let mut waiting = self.waiting();
        waiting.hidden = terminals.into_iter().collect();
        if waiting.holds_hidden() {
            self.held.notify_one();
        }
        waiting.has_output_to_go() && waiting.ring()
    }

    /// Returns once output of a hidden terminal waits.
    pub fn wait_for_hidden(&self) {
        let mut waiting = self.waiting();
        while !waiting.holds_hidden() {
            waiting = self.held.wait(waiting).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Lets go the output of the hidden terminals; true when the page must be told.
    pub fn release_hidden(&self) -> bool {
        let mut waiting = self.waiting();
        if !waiting.holds_hidden() {
            return false;
        }
        for kept in &mut waiting.outputs {
            kept.due = true;
        }
        waiting.ring()
    }

    /// Keeps the list of sessions in place of one not taken yet; true when the page must be told.
    pub fn post_sessions(&self, json: String) -> bool {
        let mut waiting = self.waiting();
        waiting.sessions = Some(json);
        waiting.ring()
    }

    /// Notes that `ui.json` changed; true when the page must be told.
    pub fn post_ui(&self) -> bool {
        let mut waiting = self.waiting();
        waiting.ui = true;
        waiting.ring()
    }

    /// Everything waiting, but the output held for hidden terminals, as the page reads it (`letters` in outbox.js): per terminal output a 0,
    /// the terminal's number, a length and the bytes; for the sessions a 1, a length and the JSON;
    /// a 2 alone when `ui.json` changed.
    /// Numbers on 4 bytes, least significant first. The next post rings again.
    pub fn take(&self) -> Vec<u8> {
        let mut waiting = self.waiting();
        waiting.rung = false;
        let mut taken = Vec::new();
        let Waiting { outputs, hidden, .. } = &mut *waiting;
        for output in outputs.extract_if(.., |output| output.goes(hidden)) {
            taken.push(OUTPUT);
            taken.extend_from_slice(&output.terminal.to_le_bytes());
            put_sized(&mut taken, &output.bytes);
        }
        if let Some(json) = waiting.sessions.take() {
            taken.push(SESSIONS);
            put_sized(&mut taken, json.as_bytes());
        }
        if std::mem::take(&mut waiting.ui) {
            taken.push(UI);
        }
        taken
    }

    fn waiting(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Output {
    fn goes(&self, hidden: &HashSet<u32>) -> bool {
        self.due || !hidden.contains(&self.terminal)
    }
}

impl Waiting {
    fn has_output_to_go(&self) -> bool {
        self.outputs.iter().any(|output| output.goes(&self.hidden))
    }

    fn holds_hidden(&self) -> bool {
        self.outputs.iter().any(|output| !output.goes(&self.hidden))
    }

    fn ring(&mut self) -> bool {
        !std::mem::replace(&mut self.rung, true)
    }
}

/// A chunk of output or a list stays far under 4 GB.
fn put_sized(taken: &mut Vec<u8>, bytes: &[u8]) {
    taken.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    taken.extend_from_slice(bytes);
}

/// Whether `bytes` ask the terminal something: what it is, a mode, a color, where the cursor is.
/// xterm.js answers when it reads them, and the program may wait for that answer only briefly.
/// A question cut between two pieces of output is not seen: it waits like the rest.
fn asks_terminal(bytes: &[u8]) -> bool {
    bytes.split(|byte| *byte == 0x1b).skip(1).any(|sequence| match sequence {
        [b'[', rest @ ..] => {
            let end = rest.iter().position(|byte| (0x40..=0x7e).contains(byte));
            end.is_some_and(|end| match rest[end] {
                b'c' | b'n' => true,
                b'p' => rest[..end].ends_with(b"$"),
                b'q' => rest.starts_with(b">"),
                b'u' => rest.starts_with(b"?"),
                _ => false,
            })
        },
        // Ended by a bell, or by the escape that starts the next sequence.
        [b']', rest @ ..] => rest.split(|byte| *byte == 0x07).next().is_some_and(|asked| asked.ends_with(b";?")),
        [b'P', b'$' | b'+', b'q', ..] => true,
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `take` gives for output alone.
    fn letters(outputs: &[(u8, &[u8])]) -> Vec<u8> {
        let mut expected = Vec::new();
        for (terminal, bytes) in outputs {
            expected.extend_from_slice(&[0, *terminal, 0, 0, 0]);
            put_sized(&mut expected, bytes);
        }
        expected
    }

    #[test]
    fn hidden_output_waits_until_released_and_goes_once() {
        let outbox = Outbox::default();
        assert!(!outbox.hide(vec![1, 2]));
        assert!(!outbox.post_output(1, b"a"));
        assert!(!outbox.post_output(2, b"b"));
        assert!(!outbox.post_output(1, b"c"));
        assert!(outbox.take().is_empty());
        assert!(outbox.release_hidden());
        assert_eq!(outbox.take(), letters(&[(1, b"ac"), (2, b"b")]));
        assert!(outbox.take().is_empty());
        assert!(!outbox.post_output(1, b"d"), "it waits again");
    }

    #[test]
    fn nothing_hidden_waiting_does_not_tell_the_page() {
        let outbox = Outbox::default();
        assert!(!outbox.release_hidden());
        outbox.hide(vec![1]);
        outbox.post_output(2, b"seen");
        outbox.take();
        assert!(!outbox.release_hidden());
    }

    #[test]
    fn what_is_seen_leaves_the_hidden_output_behind() {
        let outbox = Outbox::default();
        outbox.hide(vec![1]);
        outbox.post_output(1, b"hidden");
        assert!(outbox.post_output(2, b"seen"));
        assert_eq!(outbox.take(), letters(&[(2, b"seen")]));
        assert!(outbox.post_sessions("[]".into()));
        assert_eq!(outbox.take(), vec![1, 2, 0, 0, 0, b'[', b']']);
        assert!(outbox.post_ui());
        assert_eq!(outbox.take(), vec![2]);
        assert!(outbox.release_hidden());
        assert_eq!(outbox.take(), letters(&[(1, b"hidden")]));
    }

    #[test]
    fn a_terminal_that_shows_again_gets_its_output_at_once() {
        let outbox = Outbox::default();
        outbox.hide(vec![1, 2]);
        outbox.post_output(1, b"one");
        outbox.post_output(2, b"two");
        assert!(outbox.hide(vec![2]));
        assert!(!outbox.post_output(1, b"!"), "already told");
        assert_eq!(outbox.take(), letters(&[(1, b"one!")]));
        assert!(outbox.post_output(1, b"live"));
        // A page that loaded again hides nothing.
        outbox.take();
        assert!(outbox.hide(Vec::new()));
        assert_eq!(outbox.take(), letters(&[(2, b"two")]));
    }

    #[test]
    fn much_hidden_output_goes_before_the_time() {
        let outbox = Outbox::default();
        outbox.hide(vec![1]);
        assert!(!outbox.post_output(1, &vec![b'x'; HIDDEN_MAX - 1]));
        assert!(outbox.post_output(1, b"y"));
        assert_eq!(outbox.take().len(), 9 + HIDDEN_MAX);
        assert!(!outbox.post_output(1, b"z"));
    }

    #[test]
    fn a_hidden_program_that_asks_the_terminal_does_not_wait() {
        let outbox = Outbox::default();
        outbox.hide(vec![1]);
        assert!(!outbox.post_output(1, b"before "));
        assert!(outbox.post_output(1, b"\x1b[6n"));
        assert_eq!(outbox.take(), letters(&[(1, b"before \x1b[6n")]));

        let asks: [&[u8]; 8] =
            [b"\x1b[c", b"\x1b[>0q", b"\x1b[?u", b"\x1b[?2026$p", b"\x1b]11;?\x07", b"\x1b]10;?\x1b\\", b"\x1bP$qm\x1b\\", b"text\x1b[1m\x1b[5n"];
        for bytes in asks {
            assert!(asks_terminal(bytes), "{}", bytes.escape_ascii());
        }
        let draws: [&[u8]; 6] = [b"can you?", b"\x1b[?2026h\x1b[2;3Hc n", b"\x1b[2 q", b"\x1b[u", b"\x1b]0;ready;\x07;?", b"\x1b["];
        for bytes in draws {
            assert!(!asks_terminal(bytes), "{}", bytes.escape_ascii());
        }
    }

    #[test]
    fn the_wait_for_hidden_output_ends_when_some_waits() {
        let outbox = std::sync::Arc::new(Outbox::default());
        let (sender, woken) = std::sync::mpsc::channel();
        let waited = std::sync::Arc::clone(&outbox);
        std::thread::spawn(move || {
            waited.wait_for_hidden();
            sender.send(()).unwrap();
        });
        outbox.hide(vec![1]);
        outbox.post_output(2, b"seen");
        assert!(woken.recv_timeout(Duration::from_millis(100)).is_err(), "nothing hidden waits");
        outbox.post_output(1, b"hidden");
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn the_page_is_told_once_until_it_takes_what_waits() {
        let outbox = Outbox::default();
        assert!(outbox.post_output(1, b"a"));
        assert!(!outbox.post_output(2, b"b"));
        assert!(!outbox.post_sessions("{}".into()));
        outbox.take();
        assert!(outbox.post_output(1, b"c"));
    }

    #[test]
    fn output_keeps_its_order_and_only_the_last_list_goes() {
        let outbox = Outbox::default();
        outbox.post_output(7, b"ab");
        outbox.post_output(7, b"c");
        outbox.post_sessions("[1]".into());
        outbox.post_output(300, b"d");
        outbox.post_sessions("[2]".into());
        let mut expected = vec![0, 7, 0, 0, 0, 3, 0, 0, 0];
        expected.extend_from_slice(b"abc");
        expected.extend_from_slice(&[0, 44, 1, 0, 0, 1, 0, 0, 0, b'd']);
        expected.extend_from_slice(&[1, 3, 0, 0, 0]);
        expected.extend_from_slice(b"[2]");
        assert_eq!(outbox.take(), expected);
        assert!(outbox.take().is_empty());
    }

    #[test]
    fn a_change_of_the_ui_file_goes_once_after_the_rest() {
        let outbox = Outbox::default();
        assert!(outbox.post_ui());
        assert!(!outbox.post_ui());
        outbox.post_sessions("[]".into());
        assert_eq!(outbox.take(), vec![1, 2, 0, 0, 0, b'[', b']', 2]);
        assert!(outbox.take().is_empty());
    }
}
