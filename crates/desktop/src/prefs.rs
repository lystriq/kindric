//! What the app keeps about a session, by short id, in `sessions.json` (see `store`): the
//! short name given with F2, and whether Ctrl+Shift+K hid it. Not by session id: a `/clear`
//! changes it, and Claude Code gives the first one back once the session has no process.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A name of more characters than this is cut in the bar.
const SHORT: usize = 24;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionPrefs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl SessionPrefs {
    fn is_empty(&self) -> bool {
        self.label.is_none() && !self.hidden
    }
}

/// Hides the session `short_id` from the bar, or shows it again.
pub fn set_hidden(prefs: &mut Prefs, short_id: &str, hidden: bool) {
    let entry = prefs.entry(short_id.to_string()).or_default();
    entry.hidden = hidden;
    if entry.is_empty() {
        prefs.remove(short_id);
    }
}

pub type Prefs = BTreeMap<String, SessionPrefs>;

/// Gives the session `short_id` the short name `label`; an empty one goes back to Claude Code's name.
pub fn set_label(prefs: &mut Prefs, short_id: &str, label: &str) {
    let label = label.trim();
    let entry = prefs.entry(short_id.to_string()).or_default();
    entry.label = (!label.is_empty()).then(|| label.to_string());
    if entry.is_empty() {
        prefs.remove(short_id);
    }
}

/// Moves what older versions kept by session id under the short id of its session, for the
/// background sessions of the accounts in `account_dirs`; returns whether anything moved. Both ids
/// come from `<account>/jobs/<short id>/state.json`, a file Claude Code does not document: the
/// first conversation, and the one after the last `/clear`. Without it, the entry stays as it is.
pub fn move_to_short_ids(prefs: &mut Prefs, account_dirs: &[PathBuf]) -> bool {
    let mut moved = false;
    for job in account_dirs.iter().filter_map(|dir| std::fs::read_dir(dir.join("jobs")).ok()).flatten().flatten() {
        let Ok(short_id) = job.file_name().into_string() else { continue };
        for session_id in session_ids(&job.path()).into_iter().filter(|id| *id != short_id) {
            let Some(old) = prefs.remove(&session_id) else { continue };
            let entry = prefs.entry(short_id.clone()).or_default();
            entry.hidden |= old.hidden;
            entry.label = entry.label.take().or(old.label);
            moved = true;
        }
    }
    moved
}

/// The ids of the last and first conversations of the background session in the folder `job`, the
/// last one first: its name is the one shown lately.
fn session_ids(job: &Path) -> Vec<String> {
    #[derive(Default, Deserialize)]
    struct State {
        #[serde(rename = "resumeSessionId")]
        last: Option<String>,
        #[serde(rename = "sessionId")]
        first: Option<String>,
    }
    let state = std::fs::read(job.join("state.json")).ok().and_then(|bytes| serde_json::from_slice::<State>(&bytes).ok());
    let State { last, first } = state.unwrap_or_default();
    last.into_iter().chain(first).collect()
}

/// What a chip shows: the short name given, else Claude Code's name, cut after the last whole
/// word that fits, with "…".
pub fn short_title(label: Option<&str>, name: &str) -> String {
    if let Some(label) = label {
        return label.to_string();
    }
    if name.chars().count() <= SHORT {
        return name.to_string();
    }
    let kept: String = name.chars().take(SHORT - 1).collect();
    let word_ends_here = name.chars().nth(SHORT - 1) == Some(' ');
    let cut = match kept.rfind(' ') {
        Some(space) if space > 0 && !word_ends_here => &kept[..space],
        _ => kept.as_str(),
    };
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_given_name_comes_first() {
        assert_eq!(short_title(Some("router"), "Router CEO et flux de données Overview"), "router");
    }

    #[test]
    fn a_short_enough_name_is_kept() {
        assert_eq!(short_title(None, "migrations"), "migrations");
        assert_eq!(short_title(None, "abcdefghijklmnopqrstuvwx"), "abcdefghijklmnopqrstuvwx");
    }

    #[test]
    fn a_long_name_is_cut_after_a_whole_word() {
        let short = short_title(None, "Router CEO et flux de données Overview");
        assert_eq!(short, "Router CEO et flux de…");
        assert!(short.chars().count() <= SHORT);
    }

    #[test]
    fn a_word_ending_at_the_limit_is_kept_whole() {
        assert_eq!(short_title(None, "aaaaa bbbbb ccccc ddddd eeee"), "aaaaa bbbbb ccccc ddddd…");
    }

    #[test]
    fn one_long_word_is_cut_where_it_must() {
        assert_eq!(short_title(None, "ajouter-aide-dossiers-champs-desktop"), "ajouter-aide-dossiers-c…");
    }

    #[test]
    fn characters_are_counted_not_bytes() {
        let name = "éééééééééééééééééééééééé";
        assert_eq!(name.chars().count(), SHORT);
        assert_eq!(short_title(None, name), name);
    }

    #[test]
    fn hiding_keeps_the_name_and_showing_again_forgets_nothing_else() {
        let mut prefs = Prefs::new();
        set_label(&mut prefs, "id-1", "router");
        set_hidden(&mut prefs, "id-1", true);
        assert_eq!(prefs["id-1"], SessionPrefs { label: Some("router".into()), hidden: true });
        set_hidden(&mut prefs, "id-1", false);
        assert_eq!(prefs["id-1"], SessionPrefs { label: Some("router".into()), hidden: false });
        set_hidden(&mut prefs, "id-2", true);
        set_hidden(&mut prefs, "id-2", false);
        assert!(!prefs.contains_key("id-2"));
    }

    #[test]
    fn what_was_kept_by_session_id_moves_to_the_short_id() {
        let root = std::env::temp_dir().join(format!("kindric-prefs-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let job = |short_id: &str, state: &str| {
            let folder = root.join("jobs").join(short_id);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("state.json"), state).unwrap();
        };
        job("c5bfe439", r#"{"sessionId":"c5bfe439-first","resumeSessionId":"77aa-cleared"}"#);
        job("864fa250", r#"{"sessionId":"864fa250-first","resumeSessionId":"88bb-cleared"}"#);
        job("bc582e37", r#"{"sessionId":"bc582e37-first"}"#);
        job("a40b6e33", r#"{"sessionId":"a40b6e33-first","resumeSessionId":"a40b6e33-first"}"#);
        job("broken", "{");
        let mut prefs = Prefs::new();
        set_hidden(&mut prefs, "77aa-cleared", true);
        set_label(&mut prefs, "864fa250-first", "old name");
        set_hidden(&mut prefs, "864fa250-first", true);
        set_label(&mut prefs, "88bb-cleared", "new name");
        set_label(&mut prefs, "bc582e37-first", "router");
        set_hidden(&mut prefs, "removed-session", true);

        let dirs = [root.join("no-account"), root.clone()];
        assert!(move_to_short_ids(&mut prefs, &dirs));
        let kept = |label: Option<&str>, hidden| SessionPrefs { label: label.map(str::to_string), hidden };
        let expected = Prefs::from([
            ("864fa250".to_string(), kept(Some("new name"), true)),
            ("bc582e37".to_string(), kept(Some("router"), false)),
            ("c5bfe439".to_string(), kept(None, true)),
            ("removed-session".to_string(), kept(None, true)),
        ]);
        assert_eq!(prefs, expected);
        assert!(!move_to_short_ids(&mut prefs, &dirs), "nothing left to move");
        assert_eq!(prefs, expected);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_what_is_set_is_written() {
        let mut prefs = Prefs::new();
        set_hidden(&mut prefs, "id-1", true);
        assert_eq!(serde_json::to_string(&prefs).unwrap(), r#"{"id-1":{"hidden":true}}"#);
    }

    #[test]
    fn an_empty_name_removes_the_given_one() {
        let mut prefs = Prefs::new();
        set_label(&mut prefs, "id-1", "  router  ");
        assert_eq!(prefs["id-1"].label.as_deref(), Some("router"));
        set_label(&mut prefs, "id-1", " ");
        assert!(prefs.is_empty());
    }
}
