//! The options of `kindric ask`: the answers offered as buttons, each with its reason and its image,
//! and an image of the question itself (decision 876).
//!
//! `--choice "<label>"` offers an answer; `--why "<reason>"` and `--image <file>` after it are its
//! own. An `--image` before the first `--choice` goes with the question.
//!
//! `kindric show` takes `--image` alone (decision 878).

use std::collections::HashSet;
use std::path::PathBuf;

/// How many answers a question offers: one is no choice, and more do not read at a glance.
const FEWEST: usize = 2;
const MOST: usize = 4;
/// The most images `kindric show` puts side by side.
const MOST_SHOWN: usize = 4;
/// A label is a button: what explains it goes in `--why`.
const LONGEST_LABEL: usize = 60;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub image: Option<PathBuf>,
    pub choices: Vec<Offered>,
}

/// An answer offered, its image still where the session made it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    pub label: String,
    pub why: Option<String>,
    pub image: Option<PathBuf>,
}

/// The options written after the question and its context.
pub fn parse(words: &[&str]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut words = words.iter();
    while let Some(name) = words.next() {
        if !["--choice", "--why", "--image"].contains(name) {
            return Err(format!("{name:?} is not an option of kindric ask: --choice, --why and --image are"));
        }
        let value = words.next().map(|value| value.trim()).filter(|value| !value.is_empty());
        let value = value.ok_or_else(|| format!("{name} needs a value after it"))?;
        match (*name, options.choices.last_mut()) {
            ("--choice", _) => options.choices.push(Offered { label: label(value)?, ..Offered::default() }),
            ("--why", Some(choice)) => set_once(&mut choice.why, value.to_string(), name, &choice.label)?,
            ("--why", None) => return Err("--why gives the reason of a choice: write it after its --choice".into()),
            (_, Some(choice)) => set_once(&mut choice.image, value.into(), name, &choice.label)?,
            (_, None) => set_once(&mut options.image, value.into(), name, "the question")?,
        }
    }
    let count = options.choices.len();
    if count != 0 && !(FEWEST..=MOST).contains(&count) {
        return Err(format!("{count} --choice given: offer {FEWEST} to {MOST}, or none (the user can always type another answer)"));
    }
    let mut seen = HashSet::new();
    if let Some(twice) = options.choices.iter().find(|choice| !seen.insert(&choice.label)) {
        return Err(format!("two choices are called {:?}: the answer would not tell them apart", twice.label));
    }
    Ok(options)
}

/// The images written after the words of `kindric show`.
pub fn parse_shown(words: &[&str]) -> Result<Vec<PathBuf>, String> {
    let images = words.chunks(2).map(|pair| match pair {
        ["--image", file] if !file.trim().is_empty() => Ok(PathBuf::from(file.trim())),
        ["--image", ..] => Err("--image needs a file after it".to_string()),
        [name, ..] => Err(format!("{name:?} is not an option of kindric show: --image is")),
        [] => Err("--image needs a file after it".to_string()),
    });
    let images = images.collect::<Result<Vec<PathBuf>, String>>()?;
    if images.is_empty() || images.len() > MOST_SHOWN {
        return Err(format!("{} --image given: show 1 to {MOST_SHOWN}", images.len()));
    }
    Ok(images)
}

fn label(value: &str) -> Result<String, String> {
    if value.chars().count() > LONGEST_LABEL || value.contains('\n') {
        return Err(format!("a --choice is the text of a button, {LONGEST_LABEL} characters at most on one line: put the reason in --why"));
    }
    Ok(value.to_string())
}

fn set_once<T>(slot: &mut Option<T>, value: T, name: &str, of: &str) -> Result<(), String> {
    match slot.replace(value) {
        None => Ok(()),
        Some(_) => Err(format!("{name} is given twice for {of}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_choice_keeps_the_reason_and_the_image_written_after_it() {
        let words = ["--image", "now.png", "--choice", "On the left", "--why", " Room. ", "--image", "left.png", "--choice", "On top"];
        let expected = Options {
            image: Some("now.png".into()),
            choices: vec![
                Offered { label: "On the left".into(), why: Some("Room.".into()), image: Some("left.png".into()) },
                Offered { label: "On top".into(), ..Offered::default() },
            ],
        };
        assert_eq!(parse(&words), Ok(expected));
        assert_eq!(parse(&[]), Ok(Options::default()), "a question and its context alone, as before");
    }

    #[test]
    fn show_takes_one_to_four_images_and_nothing_else() {
        assert_eq!(parse_shown(&["--image", "a.png", "--image", " b.png "]), Ok(vec!["a.png".into(), "b.png".into()]));
        let five = ["--image", "a.png"].repeat(5);
        for (words, reason) in [
            (&[][..], "0 --image given: show 1 to 4"),
            (&five, "5 --image given"),
            (&["--image"], "needs a file"),
            (&["--image", " "], "needs a file"),
            (&["--choice", "a"], "not an option of kindric show"),
            (&["a.png"], "not an option of kindric show"),
        ] {
            let error = parse_shown(words).unwrap_err();
            assert!(error.contains(reason), "{words:?}: {error}");
        }
    }

    #[test]
    fn what_cannot_be_shown_is_refused_with_the_reason() {
        let long = "a".repeat(LONGEST_LABEL + 1);
        for (words, reason) in [
            (&["--colour", "red"][..], "not an option"),
            (&["--choice"], "needs a value"),
            (&["--choice", " "], "needs a value"),
            (&["--why", "because"], "after its --choice"),
            (&["--choice", "a"], "offer 2 to 4"),
            (&["--choice", "a", "--choice", "b", "--choice", "c", "--choice", "d", "--choice", "e"], "offer 2 to 4"),
            (&["--choice", "a", "--choice", "a"], "tell them apart"),
            (&["--choice", "a", "--why", "x", "--why", "y", "--choice", "b"], "--why is given twice for a"),
            (&["--image", "a.png", "--image", "b.png"], "--image is given twice for the question"),
            (&["--choice", &long, "--choice", "b"], "put the reason in --why"),
        ] {
            let error = parse(words).unwrap_err();
            assert!(error.contains(reason), "{words:?}: {error}");
        }
    }
}
