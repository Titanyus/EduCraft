//! Resolve written text against a supplied sign dictionary.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use serde_json::{Value, json};
use unicode_segmentation::UnicodeSegmentation;

use super::{CommandSpec, always, bad, cmd, str_param};
use crate::{Result, Session};

const RESOLVE: &str = "signs.resolve";

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![cmd!(query "signs.resolve", "Gebärdenbilder zuordnen", [], None,
        "{text, dictionary: object mapping words or phrases to arrays of candidate sign IDs} → original text and spans with UTF-8 byte offsets, status and candidates",
        always, resolve)]
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Matched,
    Ambiguous,
    Missing,
}

#[derive(Serialize)]
pub(super) struct Span<'a> {
    pub start: usize,
    pub end: usize,
    status: Status,
    pub candidates: Vec<&'a str>,
    /// Those of the candidates to show first; empty when none stands out.
    #[serde(skip)]
    pub preferred: BTreeSet<&'a str>,
}

#[derive(Default)]
struct Node<'a> {
    next: HashMap<String, usize>,
    candidates: Vec<&'a str>,
}

/// Whether a phrase may go on across `c`: a space, or the hyphen of `E-Mail`.
fn joins_words(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2011}') || (c.is_whitespace() && !matches!(c, '\n' | '\r'))
}

pub(super) fn is_term(term: &str) -> bool {
    !term.trim().is_empty() && term.split_whitespace().all(|word| word.unicode_words().next() == Some(word))
}

fn dictionary_nodes(dictionary: &serde_json::Map<String, Value>) -> Result<Vec<Node<'_>>> {
    let mut nodes = vec![Node::default()];
    for (term, value) in dictionary {
        let parts = term.split_whitespace();
        let candidates = value.as_array().ok_or_else(|| bad(RESOLVE, format!("expected an array of sign IDs for {term:?}")))?;
        let mut ids = BTreeSet::new();
        for value in candidates {
            let id = value
                .as_str()
                .filter(|id| !id.is_empty() && id.trim() == *id)
                .ok_or_else(|| bad(RESOLVE, format!("invalid sign ID for {term:?}")))?;
            ids.insert(id);
        }
        if ids.is_empty() || term.trim().is_empty() {
            return Err(bad(RESOLVE, "terms and candidate lists must be nonempty"));
        }
        let mut index = 0;
        for part in parts {
            if part.unicode_words().next() != Some(part) {
                return Err(bad(RESOLVE, format!("expected whitespace-separated words in {term:?}")));
            }
            let key = part.to_lowercase();
            if let Some(&next) = nodes[index].next.get(&key) {
                index = next;
            } else {
                let next = nodes.len();
                nodes[index].next.insert(key, next);
                nodes.push(Node::default());
                index = next;
            }
        }
        ids.extend(nodes[index].candidates.iter().copied());
        nodes[index].candidates = ids.into_iter().collect();
    }
    Ok(nodes)
}

fn resolve(_: &mut Session, params: &Value) -> Result<Value> {
    let text = str_param(params, "text").ok_or_else(|| bad(RESOLVE, "text must be a string"))?;
    let dictionary = params.get("dictionary").and_then(Value::as_object).ok_or_else(|| bad(RESOLVE, "dictionary must be an object"))?;
    Ok(json!({ "text": text, "spans": spans(text, dictionary)? }))
}

fn has_umlaut(word: &str) -> bool {
    word.contains(['ä', 'ö', 'ü'])
}

pub(super) fn spans<'a>(text: &str, dictionary: &'a serde_json::Map<String, Value>) -> Result<Vec<Span<'a>>> {
    let nodes = dictionary_nodes(dictionary)?;
    let words: Vec<_> = text.unicode_word_indices().map(|(start, word)| (start, start + word.len(), super::sign_library::normalized(word))).collect();
    let mut spans = Vec::new();
    let mut first = 0;
    while let Some(&(start, _, _)) = words.get(first) {
        let mut node = &nodes[0];
        let mut end_word = first;
        let mut candidates: &[&str] = &[];
        for (index, (word_start, _, key)) in words.iter().enumerate().skip(first) {
            if index > first && !text[words[index - 1].1..*word_start].chars().all(joins_words) {
                break;
            }
            let Some(&next) = node.next.get(key) else { break };
            node = &nodes[next];
            if !node.candidates.is_empty() {
                end_word = index;
                candidates = &node.candidates;
            }
        }
        spans.push(Span { start, end: words[end_word].1, status: Status::Missing, candidates: candidates.to_vec(), preferred: BTreeSet::new() });
        first = end_word + 1;
    }
    let missing = spans.iter().filter(|span| span.candidates.is_empty()).map(|span| super::sign_library::normalized(&text[span.start..span.end]));
    let analyses = super::german::lemmas(missing);
    for span in spans.iter_mut().filter(|span| span.candidates.is_empty()) {
        let surface = super::sign_library::normalized(&text[span.start..span.end]);
        let Some(forms) = analyses.get(&surface) else { continue };
        let mut known: Vec<(&str, &[&str])> = forms
            .iter()
            .filter_map(|form| Some((form.as_str(), nodes[*nodes[0].next.get(form)?].candidates.as_slice())))
            .filter(|(_, ids)| !ids.is_empty())
            .collect();
        // `schöne` belongs to `schön`; `schon` was only a guess in case there is no such word.
        let guesses: BTreeSet<String> =
            known.iter().filter(|(form, _)| has_umlaut(form)).map(|(form, _)| super::german::without_umlauts(form)).collect();
        known.retain(|(form, _)| !guesses.contains(*form));
        // In lower case it is no noun: `ich wünsche` is `wünschen`, while `Wünsche` may be `Wunsch`.
        if has_umlaut(&surface) && text[span.start..].starts_with(char::is_lowercase) {
            span.preferred = known.iter().filter(|(form, _)| has_umlaut(form)).flat_map(|(_, ids)| ids.iter().copied()).collect();
        }
        let ids: BTreeSet<_> = known.into_iter().flat_map(|(_, ids)| ids.iter().copied()).collect();
        span.candidates = ids.into_iter().collect();
    }
    for span in &mut spans {
        span.status = match span.candidates.len() {
            0 => Status::Missing,
            1 => Status::Matched,
            _ => Status::Ambiguous,
        };
    }
    Ok(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_inflections_without_changing_text_or_overriding_direct_matches() -> Result<()> {
        let result = Session::with_new().execute(
            RESOLVE,
            &json!({
                "text":"Äpfel, kaufte Häuser.\nKinder",
                "dictionary":{"Apfel":["a"],"kaufen":["k"],"Haus":["h"],"Kinder":["plural"],"Kind":["singular"]}
            }),
        )?;
        for (i, id) in ["a", "k", "h", "plural"].iter().enumerate() {
            assert_eq!(result["spans"][i]["candidates"], json!([id]));
        }
        assert_eq!(result["text"], "Äpfel, kaufte Häuser.\nKinder");
        Ok(())
    }

    #[test]
    fn resolves_longest_phrase_without_crossing_punctuation() -> Result<()> {
        let text = "Guten Morgen! guten, Morgen. ÄPFEL 5.";
        let result = Session::with_new().execute(
            RESOLVE,
            &json!({
                "text": text,
                "dictionary": {
                    "guten": ["greeting"],
                    "guten Morgen": ["good-morning"],
                    "äpfel": ["apple"],
                    "5": ["five"]
                }
            }),
        )?;
        assert_eq!(result["text"], text);
        let expected = [
            ("Guten Morgen", "matched", json!(["good-morning"])),
            ("guten", "matched", json!(["greeting"])),
            ("Morgen", "missing", json!([])),
            ("ÄPFEL", "matched", json!(["apple"])),
            ("5", "matched", json!(["five"])),
        ];
        let spans = result["spans"].as_array().ok_or_else(|| bad(RESOLVE, "expected spans"))?;
        assert_eq!(spans.len(), expected.len());
        for (span, (surface, status, candidates)) in spans.iter().zip(expected) {
            let start = span["start"].as_u64().ok_or_else(|| bad(RESOLVE, "expected start"))? as usize;
            let end = span["end"].as_u64().ok_or_else(|| bad(RESOLVE, "expected end"))? as usize;
            assert_eq!(text.get(start..end), Some(surface));
            assert_eq!(span["status"], status);
            assert_eq!(span["candidates"], candidates);
        }
        Ok(())
    }

    #[test]
    fn retains_distinct_candidates_and_rejects_bad_entries() -> Result<()> {
        let mut session = Session::with_new();
        let result = session.execute(
            RESOLVE,
            &json!({
                "text": "Bank",
                "dictionary": { "Bank": ["seat", "seat"], "bank": ["finance"] }
            }),
        )?;
        assert_eq!(result["spans"][0]["status"], "ambiguous");
        assert_eq!(result["spans"][0]["candidates"], json!(["finance", "seat"]));
        for dictionary in [json!({"bank": []}), json!({"bank": [""]}), json!({"bank": "seat"}), json!({"!": ["seat"]})] {
            assert!(session.execute(RESOLVE, &json!({"text": "Bank", "dictionary": dictionary})).is_err());
        }
        Ok(())
    }
}
