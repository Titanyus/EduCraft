//! German lemma candidates. The sign library decides which candidates actually exist.
use std::collections::{BTreeSet, HashMap};

type Analyses = HashMap<String, BTreeSet<String>>;

/// `form lemma…` lines in byte order: the forms the rules below would miss or mistake.
/// Written by `data/make_german_forms.py` from German Wiktionary (CC BY-SA 4.0).
const FORMS: &str = include_str!("../../data/german-forms.txt");

pub(super) fn lemmas(words: impl Iterator<Item = String>) -> Analyses {
    let words: BTreeSet<_> = words.filter(|w| w.len() <= 96 && w.chars().all(char::is_alphabetic)).collect();
    words.into_iter().map(|word| (word.clone(), candidates(&word, |form| listed(FORMS, form)))).collect()
}

/// The base form of `word` when only one is likely; `None` for a base form and in case of doubt.
pub(super) fn known_lemma(word: &str) -> Option<String> {
    static KNOWN: std::sync::OnceLock<BTreeSet<&str>> = std::sync::OnceLock::new();
    let known = KNOWN.get_or_init(|| FORMS.lines().flat_map(|line| line.split_whitespace().skip(1)).collect());
    if known.contains(word) {
        return None;
    }
    let mut forms = lemmas(std::iter::once(word.to_owned())).remove(word)?;
    forms.retain(|form| known.contains(form.as_str()));
    // `schöne` belongs to `schön`, not to `schon`.
    let guesses: Vec<String> = forms.iter().filter(|form| **form != without_umlauts(form)).map(|form| without_umlauts(form)).collect();
    forms.retain(|form| !guesses.contains(form));
    if forms.len() == 1 { forms.pop_first() } else { None }
}

/// What the list says about `word`; without an entry, the rules and the listed forms it extends.
fn candidates<'a>(word: &str, listed: impl Fn(&str) -> Option<&'a str>) -> BTreeSet<String> {
    if let Some(lemmas) = listed(word) {
        return lemmas.split(' ').map(str::to_owned).collect();
    }
    let mut forms = regular_forms(word);
    // Endings of listed stems: größte, gegangene, gingen.
    for ending in ["e", "en", "er", "es", "em", "n", "st", "t"] {
        if let Some(lemmas) = word.strip_suffix(ending).filter(|s| s.chars().count() >= 3).and_then(&listed) {
            forms.extend(lemmas.split(' ').map(str::to_owned));
        }
    }
    forms.remove(word);
    forms
}

/// `text` with every umlaut as its plain vowel: how a noun or adjective may look before inflection.
pub(super) fn without_umlauts(text: &str) -> String {
    text.replace('ä', "a").replace('ö', "o").replace('ü', "u")
}

fn listed<'a>(list: &'a str, form: &str) -> Option<&'a str> {
    let mut rest = list;
    while !rest.is_empty() {
        let middle = rest.floor_char_boundary(rest.len() / 2);
        let start = rest[..middle].rfind('\n').map_or(0, |at| at + 1);
        let (line, after) = rest[start..].split_once('\n').unwrap_or((&rest[start..], ""));
        let (key, lemmas) = line.split_once(' ')?;
        match key.cmp(form) {
            // Git may check the list out with Windows line ends.
            std::cmp::Ordering::Equal => return Some(lemmas.trim_end()),
            std::cmp::Ordering::Less => rest = after,
            std::cmp::Ordering::Greater => rest = &rest[..start],
        }
    }
    None
}

fn regular_forms(word: &str) -> BTreeSet<String> {
    let mut forms = BTreeSet::new();
    // Noun plurals and adjective endings, including Häuser, Kindern and rote.
    for ending in ["", "e", "en", "n", "er", "ern", "es", "em", "s"] {
        if let Some(stem) = word.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
            forms.insert(stem.into());
            forms.insert(without_umlauts(stem));
        }
    }
    // Comparisons and derived nouns: kleineres, schönsten, Lehrerinnen, Ergebnisse.
    for ending in ["", "e", "en", "er", "es", "em"] {
        let Some(compared) = word.strip_suffix(ending) else { continue };
        for degree in ["er", "st", "est"] {
            if let Some(stem) = compared.strip_suffix(degree).filter(|s| s.chars().count() >= 3) {
                forms.insert(stem.into());
                forms.insert(without_umlauts(stem));
            }
        }
        if compared.ends_with("inn") || compared.ends_with("niss") {
            forms.insert(compared[..compared.len() - 1].into());
        }
        // Verbs in -ieren have no ge-: repariertes.
        if let Some(stem) = compared.strip_suffix("iert") {
            forms.insert(format!("{stem}ieren"));
        }
    }
    // Weak verbs including dental stems and participles (arbeitet, kaufte, gespielt).
    for ending in ["e", "st", "t", "te", "ten", "test", "tet", "est", "et", "ete", "eten", "etest", "etet"] {
        if let Some(stem) = word.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
            forms.insert(format!("{stem}en"));
            if stem.ends_with("el") || stem.ends_with("er") {
                forms.insert(format!("{stem}n"));
            }
        }
    }
    // Participles, also as adjectives: gespielt, gespielte, gespielter.
    if let Some(base) = word.strip_prefix("ge") {
        for ending in ["t", "te", "ten", "ter", "tes", "tem", "et", "ete", "eten", "eter", "etes", "etem"] {
            if let Some(stem) = base.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
                forms.insert(format!("{stem}en"));
            }
        }
    }
    forms.remove(word);
    forms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lemmas_of(word: &str) -> BTreeSet<String> {
        lemmas(std::iter::once(word.to_owned())).remove(word).unwrap_or_default()
    }

    #[test]
    fn finds_irregular_forms_and_their_endings() {
        for (form, lemma) in [
            ("ist", "sein"),
            ("sind", "sein"),
            ("gab", "geben"),
            ("gingen", "gehen"),
            ("geschriebenes", "schreiben"),
            ("größten", "groß"),
            ("besser", "gut"),
            ("hohe", "hoch"),
            ("viren", "virus"),
            ("preise", "preis"),
            ("anfängt", "anfangen"),
            ("kaufte", "kaufen"),
            ("häusern", "haus"),
        ] {
            assert!(lemmas_of(form).contains(lemma), "{form}: {:?}", lemmas_of(form));
        }
    }

    #[test]
    fn the_list_may_have_windows_line_ends() {
        let list = "gab geben\r\nging gehen\r\nist essen sein\r\n";
        assert_eq!(["gab", "ging", "ist", "x"].map(|form| listed(list, form)), [Some("geben"), Some("gehen"), Some("essen sein"), None]);
    }

    #[test]
    fn a_listed_form_leaves_out_the_wrong_guesses_of_the_rules() {
        assert!(!lemmas_of("wäre").contains("ware"));
        assert!(!lemmas_of("planeten").contains("planen"));
        // Letters have forms of their own in the source: `des Es`.
        assert!(lemmas_of("es").is_empty());
    }

    /// Keeps of all forms (see `data/make_german_forms.py`) those that need their own line.
    #[test]
    fn writes_the_list_when_asked() -> std::io::Result<()> {
        let Some(source) = std::env::var_os("EDUCRAFT_GERMAN_FORMS") else { return Ok(()) };
        let all = std::fs::read_to_string(source)?;
        let mut entries: Vec<(&str, &str)> = all.lines().filter_map(|line| line.split_once(' ')).collect();
        let known: BTreeSet<&str> = entries.iter().flat_map(|(_, lemmas)| lemmas.split(' ')).collect();
        // Short forms first, because longer ones build on them.
        entries.sort_by_key(|(form, _)| form.len());
        let mut kept: HashMap<&str, &str> = HashMap::new();
        for (form, lemmas) in entries {
            let guessed = candidates(form, |form| kept.get(form).copied());
            if !guessed.iter().map(String::as_str).filter(|lemma| known.contains(lemma)).eq(lemmas.split(' ')) {
                kept.insert(form, lemmas);
            }
        }
        let mut lines: Vec<String> = kept.iter().map(|(form, lemmas)| format!("{form} {lemmas}\n")).collect();
        lines.sort_by(|a, b| a.split(' ').next().cmp(&b.split(' ').next()));
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/data/german-forms.txt"), lines.concat())
    }
}
