//! German lemma candidates. The sign library decides which candidates actually exist.
use std::collections::{BTreeSet, HashMap};

type Analyses = HashMap<String, BTreeSet<String>>;

pub(super) fn lemmas(words: impl Iterator<Item = String>) -> Analyses {
    let words: BTreeSet<_> = words.filter(|w| w.len() <= 96 && w.chars().all(char::is_alphabetic)).collect();
    let mut result = Analyses::new();
    #[cfg(not(target_arch = "wasm32"))]
    if !words.is_empty() && crate::file_access::current().is_none() {
        analyze(&words, &mut result);
    }
    for word in words {
        result.entry(word.clone()).or_insert_with(|| regular_forms(&word));
    }
    result
}

fn regular_forms(word: &str) -> BTreeSet<String> {
    let mut forms = BTreeSet::new();
    // Noun plurals and adjective endings, including Häuser, Kindern and rote.
    for ending in ["", "e", "en", "n", "er", "ern", "es", "em", "s"] {
        if let Some(stem) = word.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
            forms.insert(stem.into());
            forms.insert(stem.replace('ä', "a").replace('ö', "o").replace('ü', "u"));
        }
    }
    // Weak verbs including dental stems and participles (arbeitet, kaufte, gespielt).
    for ending in ["e", "st", "t", "te", "ten", "test", "tet", "est", "et", "ete", "eten", "etest", "etet"] {
        if let Some(stem) = word.strip_suffix(ending).filter(|s| s.chars().count() >= 3) {
            forms.insert(format!("{stem}en"));
            if stem.ends_with("el") || stem.ends_with("er") {
                forms.insert(format!("{stem}n"));
            }
            if matches!(ending, "t" | "et")
                && let Some(base) = stem.strip_prefix("ge").filter(|s| s.chars().count() >= 3)
            {
                forms.insert(format!("{base}en"));
            }
        }
    }
    forms.remove(word);
    forms
}

#[cfg(not(target_arch = "wasm32"))]
fn analyze(words: &BTreeSet<String>, result: &mut Analyses) {
    use std::{env, process::Command};
    let Some(path) = env::var_os("PATH") else { return };
    let executable = format!("dwdsmor{}", env::consts::EXE_SUFFIX);
    let Some(program) = env::split_paths(&path).filter(|dir| dir.is_absolute()).map(|dir| dir.join(&executable)).find(|p| p.is_file()) else {
        return;
    };
    // DWDSmor distinguishes capitalized nouns from verbs. Send both spellings in batches.
    let mut batch = Vec::new();
    let mut bytes = 0;
    for word in words {
        let Some(first) = word.chars().next() else { continue };
        batch.push(word.clone());
        batch.push(format!("{}{}", first.to_uppercase(), &word[first.len_utf8()..]));
        bytes += word.len() * 2 + 4;
        if bytes < 12000 && Some(word) != words.last() {
            continue;
        }
        let mut command = Command::new(&program);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let Ok(output) = command.env("PYTHONUTF8", "1").args(["-q", "--"]).args(&batch).output() else { return };
        if !output.status.success() {
            return;
        }
        let Ok(table) = std::str::from_utf8(&output.stdout) else { return };
        for row in table.lines().skip(1) {
            let mut fields = row.split('\t').map(str::trim);
            if let (Some(surface), Some(lemma)) = (fields.next(), fields.next())
                && !lemma.is_empty()
                && words.contains(&surface.to_lowercase())
            {
                result.entry(surface.to_lowercase()).or_default().insert(lemma.to_lowercase());
            }
        }
        batch.clear();
        bytes = 0;
    }
}
