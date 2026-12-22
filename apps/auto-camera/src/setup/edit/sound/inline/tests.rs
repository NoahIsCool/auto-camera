//! Tests of the inline list edits: text in, text out, for the layouts a
//! list written by hand comes in. Every result must still parse.

use toml_edit::{DocumentMut, Item};

use super::*;

/// One line, the common form.
const ONE_LINE: &str = "list = [{ id = \"a\" }, { id = \"b\" }]\n";

/// One line with spaces inside the brackets.
const SPACED: &str = "list = [ { id = \"a\" }, { id = \"b\" } ]\n";

/// A line each, a comma after the last entry, and a comment above and
/// beside every entry.
const LINES: &str = "\
# Inputs.
list = [
  # First.
  { id = \"a\" }, # end of a
  # Second.
  { id = \"b\" }, # end of b
]
";

/// A line each without a comma after the last entry.
const NO_COMMA: &str = "\
list = [
  { id = \"a\" },
  { id = \"b\" } # end of b
]
";

/// `text`, a file whose key `list` is an inline list, after `edit`. The
/// result is valid TOML.
fn edited(text: &str, edit: impl FnOnce(&mut Array)) -> String {
    let mut doc: DocumentMut = text.parse().expect("TOML");
    let list = doc.get_mut("list").and_then(Item::as_array_mut);
    edit(list.expect("an inline list"));
    let out = doc.to_string();
    if let Err(e) = out.parse::<DocumentMut>() {
        panic!("{e}\n{out}");
    }
    out
}

/// A new entry with the id `id`.
fn entry(id: &str) -> InlineTable {
    let mut table = InlineTable::new();
    table.insert("id", id.into());
    table
}

/// `text` with the first entry of its list rewritten by `keys`.
fn rewritten(text: &str, keys: impl FnOnce(&mut dyn TableLike)) -> String {
    edited(text, |list| {
        let Some(Value::InlineTable(table)) = list.get_mut(0) else {
            panic!("an inline table");
        };
        rewrite(table, keys);
    })
}

#[test]
fn a_new_entry_follows_the_last_one_on_its_line() {
    let out = edited(ONE_LINE, |list| assert_eq!(push(list, entry("new")), 2));
    assert_eq!(
        out,
        "list = [{ id = \"a\" }, { id = \"b\" }, { id = \"new\" }]\n"
    );
    // The space before the bracket stays before the bracket.
    let out = edited(SPACED, |list| assert_eq!(push(list, entry("new")), 2));
    assert_eq!(
        out,
        "list = [ { id = \"a\" }, { id = \"b\" }, { id = \"new\" } ]\n"
    );
    // The first entry of an empty list.
    let out = edited("list = []\n", |list| {
        assert_eq!(push(list, entry("new")), 0);
    });
    assert_eq!(out, "list = [{ id = \"new\" }]\n");
}

#[test]
fn a_new_entry_gets_a_line_of_its_own_and_every_comment_stays_with_its_entry() {
    let out = edited(LINES, |list| assert_eq!(push(list, entry("new")), 2));
    assert_eq!(
        out,
        "\
# Inputs.
list = [
  # First.
  { id = \"a\" }, # end of a
  # Second.
  { id = \"b\" }, # end of b
  { id = \"new\" },
]
"
    );
    // Without a comma after the last entry, that entry gets one, and its
    // comment stays on its line.
    let out = edited(NO_COMMA, |list| assert_eq!(push(list, entry("new")), 2));
    assert_eq!(
        out,
        "\
list = [
  { id = \"a\" },
  { id = \"b\" }, # end of b
  { id = \"new\" }
]
"
    );
    // A comment ends its line: the new entry cannot join it there.
    let out = edited("list = [{ id = \"a\" }, # end of a\n]\n", |list| {
        push(list, entry("new"));
    });
    assert_eq!(
        out,
        "list = [{ id = \"a\" }, # end of a\n{ id = \"new\" },\n]\n"
    );
}

#[test]
fn a_removed_entry_takes_its_own_comments_and_leaves_the_others() {
    assert_eq!(
        edited(LINES, |list| remove(list, 0)),
        "\
# Inputs.
list = [
  # Second.
  { id = \"b\" }, # end of b
]
"
    );
    assert_eq!(
        edited(LINES, |list| remove(list, 1)),
        "\
# Inputs.
list = [
  # First.
  { id = \"a\" }, # end of a
]
"
    );
    // One in the middle: the comment beside the entry before it is in the
    // removed entry's prefix, and stays.
    let three = LINES.replace("]\n", "  # Third.\n  { id = \"c\" }, # end of c\n]\n");
    assert_eq!(
        edited(&three, |list| remove(list, 1)),
        "\
# Inputs.
list = [
  # First.
  { id = \"a\" }, # end of a
  # Third.
  { id = \"c\" }, # end of c
]
"
    );
    assert_eq!(
        edited(NO_COMMA, |list| remove(list, 0)),
        "list = [\n  { id = \"b\" } # end of b\n]\n"
    );
    // The bracket stays on its own line.
    assert_eq!(
        edited(NO_COMMA, |list| remove(list, 1)),
        "list = [\n  { id = \"a\" }\n]\n"
    );
    assert_eq!(
        edited(ONE_LINE, |list| remove(list, 0)),
        "list = [{ id = \"b\" }]\n"
    );
    assert_eq!(
        edited(ONE_LINE, |list| remove(list, 1)),
        "list = [{ id = \"a\" }]\n"
    );
    assert_eq!(
        edited(SPACED, |list| remove(list, 1)),
        "list = [ { id = \"a\" } ]\n"
    );
    // An entry that shares the line of the one removed takes its place,
    // without the comment that was about the removed one.
    let shared = "list = [\n  # First.\n  { id = \"a\" }, { id = \"b\" },\n]\n";
    assert_eq!(
        edited(shared, |list| remove(list, 0)),
        "list = [\n  { id = \"b\" },\n]\n"
    );
}

#[test]
fn the_last_entry_leaves_an_empty_list() {
    for text in [
        "list = [{ id = \"a\" }]\n",
        "list = [ { id = \"a\" } ]\n",
        "list = [\n  # The only one.\n  { id = \"a\" }, # end of a\n]\n",
        "list = [\n  { id = \"a\" } # end of a\n]\n",
    ] {
        assert_eq!(edited(text, |list| remove(list, 0)), "list = []\n");
    }
    // A comment about the list itself is not an entry's, and stays.
    assert_eq!(
        edited("list = [ # all of them\n  { id = \"a\" },\n]\n", |list| {
            remove(list, 0);
        }),
        "list = [ # all of them\n]\n"
    );
}

#[test]
fn adding_an_entry_and_removing_it_gives_back_the_text() {
    for text in [ONE_LINE, SPACED, LINES, NO_COMMA, "list = []\n"] {
        let out = edited(text, |list| {
            let at = push(list, entry("new"));
            remove(list, at);
        });
        assert_eq!(out, text);
    }
}

#[test]
fn removing_an_entry_that_is_not_there_changes_nothing() {
    for text in [ONE_LINE, LINES, "list = []\n", "list = [1, 2]\n"] {
        assert_eq!(edited(text, |list| remove(list, 7)), text);
    }
}

#[test]
fn a_rewritten_entry_keeps_the_text_before_its_brace() {
    let text = "list = [{ id = \"a\", kind = \"device\", channels = [3, 4] }]\n";
    // The last key goes: the space before the brace stays.
    let out = rewritten(text, |table| {
        table.remove("channels");
    });
    assert_eq!(out, "list = [{ id = \"a\", kind = \"device\" }]\n");
    // Keys are added after the last one: no space is left before the
    // comma that now follows it.
    let out = rewritten(text, |table| {
        table.insert("name", toml_edit::value("X"));
        table.insert("uid", toml_edit::value("U"));
    });
    assert_eq!(
        out,
        "list = [{ id = \"a\", kind = \"device\", channels = [3, 4], name = \"X\", uid = \"U\" }]\n"
    );
    // A key in the middle goes, or nothing changes: the text is as it was.
    let out = rewritten(text, |table| {
        table.remove("kind");
    });
    assert_eq!(out, "list = [{ id = \"a\", channels = [3, 4] }]\n");
    assert_eq!(rewritten(text, |_| {}), text);
    // A file written without spaces keeps its own spacing.
    let tight = "list = [{id=\"a\",channels=[3,4]}]\n";
    let out = rewritten(tight, |table| {
        table.remove("channels");
    });
    assert_eq!(out, "list = [{id=\"a\"}]\n");
}

#[test]
fn a_rewritten_entry_over_several_lines_keeps_its_comments() {
    let text = "\
list = [
  {
    id = \"a\", # the desk
    kind = \"device\",
    channels = [3, 4] # main out
  }
]
";
    let out = rewritten(text, |table| {
        table.remove("channels");
    });
    assert_eq!(
        out,
        "\
list = [
  {
    id = \"a\", # the desk
    kind = \"device\" # main out
  }
]
"
    );
    let out = rewritten(text, |table| {
        table.insert("name", toml_edit::value("X"));
    });
    assert!(
        out.contains("# the desk") && out.contains("# main out"),
        "{out}"
    );
    assert!(
        out.contains("channels = [3, 4], name = \"X\" # main out"),
        "{out}"
    );
}

#[test]
fn an_entry_made_here_is_printed_with_the_usual_spacing() {
    let out = edited(ONE_LINE, |list| {
        let at = push(list, entry("new"));
        let Some(Value::InlineTable(table)) = list.get_mut(at) else {
            panic!("an inline table");
        };
        rewrite(table, |table| {
            table.insert("kind", toml_edit::value("device"));
            table.insert("uid", toml_edit::value("U"));
        });
    });
    assert_eq!(
        out,
        "list = [{ id = \"a\" }, { id = \"b\" }, { id = \"new\", kind = \"device\", uid = \"U\" }]\n"
    );
}
