#!/usr/bin/env python3
"""List the inflected German forms recorded in a German Wiktionary dump.

    python3 make_german_forms.py dewiktionary-<date>-pages-articles.xml.bz2 all-forms.txt
    EDUCRAFT_GERMAN_FORMS=all-forms.txt cargo test -p deckcraft-engine --lib german::tests::writes

The first step reads the inflection tables of the entries and writes every form with its
base forms. The second keeps what the rules in `src/cmd/german.rs` get wrong and writes
`german-forms.txt`. Dumps: https://dumps.wikimedia.org/dewiktionary/ (CC BY-SA 4.0).
"""

import bz2
import collections
import re
import sys

WORD = re.compile(r"[a-zäöüßéèêàâçñôîûëï]{1,40}")
TABLE = re.compile(r"\{\{Deutsch (Verb|Substantiv|Adjektiv) Übersicht")
ENDINGS = ("", "e", "en", "er", "es", "em")


def tables(dump):
    """Yield title, word class and named values of each inflection table."""
    title = namespace = table = None
    with bz2.open(dump, "rt", encoding="utf-8") as lines:
        for line in lines:
            if table is not None:
                if line.startswith("|"):
                    name, _, value = line[1:].partition("=")
                    table[2].append((name.strip(), re.sub(r"&lt;.*?&gt;|&\w+;", "", value).strip()))
                    continue
                # Values may run over several lines, so only a closing or new template ends it.
                if not line.startswith(("}}", "{{")) and "</text>" not in line:
                    continue
                yield table
                table = None
            if line.startswith("    <title>"):
                title = line[11:-9]
            elif line.startswith("    <ns>"):
                namespace = line[8:-6]
            elif namespace == "0" and (found := TABLE.match(line)):
                table = (title, found[1], [])


def noun(name, value):
    if name.startswith(("Nominativ", "Genitiv", "Dativ", "Akkusativ")):
        yield re.sub(r"^(der|die|das|des|dem|den) ", "", value)


def adjective(name, value):
    stem = value.removeprefix("am ")
    if name.startswith("Superlativ"):
        stem = stem.removesuffix("en")
    elif not name.startswith(("Positiv", "Komparativ")):
        return
    for ending in ENDINGS:
        yield stem + ending
    if name.startswith("Positiv"):
        # hoch → hohe, teuer → teure, dunkel → dunkle
        short = "hoh" if stem == "hoch" else re.sub(r"e([lr])$", r"\1", stem)
        for ending in ENDINGS[1:]:
            yield short + ending


def verb(title, name, value):
    value = value.rstrip("!")
    main, _, particle = value.partition(" ")
    if " " in particle:
        return
    if name.startswith(("Präsens", "Imperativ")):
        forms = [main]
    elif name.startswith(("Präteritum", "Konjunktiv")):
        endings = ("", "st", "t", "n") if main.endswith("e") else ("", "st", "t", "est", "et", "en")
        forms = [main + ending for ending in endings]
    elif name.startswith("Partizip"):
        forms = [main + ending for ending in ENDINGS]
    else:
        return
    # A subordinate clause joins the particle: „weil es anfängt“.
    yield from (particle + form for form in forms)
    if particle and title.startswith(particle):
        yield f"{particle}zu{title[len(particle):]}"


def main(dump, target):
    forms = collections.defaultdict(set)
    for title, kind, values in tables(dump):
        base = title.lower()
        if not WORD.fullmatch(base):
            continue
        for name, value in values:
            found = noun(name, value) if kind == "Substantiv" else adjective(name, value) if kind == "Adjektiv" else verb(title, name, value)
            for form in found:
                if WORD.fullmatch(form.lower()) and form.lower() != base:
                    forms[form.lower()].add(base)
    # The only verb whose plural the tables leave out although it is irregular.
    for form in ("sind", "seid", "seien", "seiest", "seiet"):
        forms[form].add("sein")
    with open(target, "w", encoding="utf-8", newline="\n") as out:
        out.writelines(f"{form} {' '.join(sorted(bases))}\n" for form, bases in sorted(forms.items()))


if __name__ == "__main__":
    main(*sys.argv[1:])
