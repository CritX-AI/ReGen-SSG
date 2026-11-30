//! Typed YAML source navigation regressions.

use super::{NodeKind, PathSegment, Position, SourceIndexer, SourceNode, index_source};
use crate::test_support::tempdir;
use std::fs;

fn position(line: usize, column: usize) -> Position {
    Position { line, column }
}

fn config_root() -> tempfile::TempDir {
    let root = tempdir();
    fs::write(
        root.path().join("regen.toml"),
        r#"[site]
title = "Navigation"
base_url = "https://example.com"
default_language = "en"

[[languages]]
code = "en"
name = "English"

[[languages]]
code = "de"
name = "Deutsch"
"#,
    )
    .unwrap();
    root
}

fn node<'a>(nodes: &'a [SourceNode], path: &[PathSegment]) -> &'a SourceNode {
    nodes
        .iter()
        .find(|candidate| candidate.path == path)
        .unwrap_or_else(|| panic!("missing node at {path:?}"))
}

fn key(value: &str) -> PathSegment {
    PathSegment::Key(value.to_owned())
}

#[test]
fn nested_block_and_flow_values_keep_typed_paths_and_boundaries() {
    let source = "title: Plain\ndata:\n  cards:\n    - title: first\n      \"a.b[0]\": second\n      nested: {items: [zero, {label: one}]}\n  empty:\n";
    let index = SourceIndexer::new(source).run().unwrap();

    let title = node(&index, &[key("title")]);
    assert_eq!(title.kind, NodeKind::Scalar);
    assert_eq!(title.start, position(1, 1));
    assert_eq!(title.value, position(1, 8));
    assert_eq!(title.end, position(1, 13));

    let cards = node(&index, &[key("data"), key("cards")]);
    assert_eq!(cards.kind, NodeKind::Sequence);
    assert_eq!(cards.value, position(4, 5));
    assert_eq!(cards.start, position(3, 3));

    let card = node(&index, &[key("data"), key("cards"), PathSegment::Index(0)]);
    assert_eq!(card.kind, NodeKind::Mapping);
    assert_eq!(card.start, position(4, 7));
    assert_eq!(card.value, position(4, 7));

    let quoted = node(
        &index,
        &[
            key("data"),
            key("cards"),
            PathSegment::Index(0),
            key("a.b[0]"),
        ],
    );
    assert_eq!(quoted.kind, NodeKind::Scalar);
    assert_eq!(quoted.start, position(5, 7));
    assert_eq!(quoted.value, position(5, 17));

    let nested = node(
        &index,
        &[
            key("data"),
            key("cards"),
            PathSegment::Index(0),
            key("nested"),
        ],
    );
    assert_eq!(nested.kind, NodeKind::Mapping);
    assert_eq!(nested.start, position(6, 7));
    assert_eq!(nested.value, position(6, 15));
    assert!(nested.end.line == 6 && nested.end.column > nested.value.column);

    assert_eq!(
        node(
            &index,
            &[
                key("data"),
                key("cards"),
                PathSegment::Index(0),
                key("nested"),
                key("items"),
                PathSegment::Index(1),
                key("label"),
            ],
        )
        .kind,
        NodeKind::Scalar
    );
    assert_eq!(
        node(&index, &[key("data"), key("empty")]).kind,
        NodeKind::Scalar
    );
}

#[test]
fn unicode_crlf_and_aliases_use_scalar_columns_and_authored_locations() {
    let source = "# comment\r\ntitle: \"Grüße\"\r\ndata:\r\n  \"a.b[0]\": café\r\nanchor: &name value\r\nalias: *name\r\n";
    let index = SourceIndexer::new(source).run().unwrap();

    let title = node(&index, &[key("title")]);
    assert_eq!(title.start, position(2, 1));
    assert_eq!(title.value, position(2, 8));
    assert_eq!(title.end, position(2, 15));

    let unicode_key = node(&index, &[key("data"), key("a.b[0]")]);
    assert_eq!(unicode_key.start, position(4, 3));
    assert_eq!(unicode_key.value, position(4, 13));
    assert_eq!(unicode_key.end, position(4, 17));

    let alias = node(&index, &[key("alias")]);
    assert_eq!(alias.kind, NodeKind::Alias);
    assert_eq!(alias.start, position(6, 1));
    assert_eq!(alias.value, position(6, 8));
    assert_eq!(alias.end, position(6, 13));
}

#[test]
fn comments_and_root_scalars_are_supported_without_path_ambiguity() {
    let index = SourceIndexer::new("# above\nplain # trailing\n")
        .run()
        .unwrap();
    assert_eq!(index.len(), 1);
    assert_eq!(index[0].path, Vec::<PathSegment>::new());
    assert_eq!(index[0].kind, NodeKind::Scalar);

    let index = SourceIndexer::new("items: [one, two]\n").run().unwrap();
    assert_eq!(
        node(&index, &[key("items"), PathSegment::Index(1)]).kind,
        NodeKind::Scalar
    );
}

#[test]
fn ambiguous_or_invalid_documents_fail_closed() {
    for source in [
        "",
        "  \n",
        "# only a comment\n",
        "---\n",
        "value: [\n",
        "value: one\nvalue: two\n",
        "\"value\": one\nvalue: two\n",
        "? [complex, key]\n: value\n",
        "? {complex: key}\n: value\n",
        "anchor: &name key\n? *name\n: value\n",
        "first: one\n---\nsecond: two\n",
    ] {
        assert!(
            SourceIndexer::new(source).run().is_err(),
            "source unexpectedly accepted: {source:?}"
        );
    }
}

#[test]
fn source_index_loads_configured_language_order_without_writes() {
    let root = config_root();
    let index = index_source(root.path(), "title: hello\n").unwrap();
    assert_eq!(index.format, 1);
    assert_eq!(
        index
            .languages
            .iter()
            .map(|language| (language.code.as_str(), language.name.as_str()))
            .collect::<Vec<_>>(),
        [("en", "English"), ("de", "Deutsch")]
    );
    assert!(!root.path().join(".regen-stage").exists());
    assert!(!root.path().join(".regen-previous").exists());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn missing_config_is_an_explicit_error() {
    let root = tempdir();
    let error = index_source(root.path(), "title: hello\n").unwrap_err();
    assert!(format!("{error:#}").contains("regen.toml"));
}

#[test]
fn library_source_input_is_bounded() {
    let root = config_root();
    let source = "a".repeat(8 * 1024 * 1024 + 1);
    let error = index_source(root.path(), &source).unwrap_err();
    assert!(format!("{error:#}").contains("8 MiB"));
}

#[test]
fn source_index_does_not_execute_configured_hooks() {
    let root = config_root();
    let config = format!(
        "{}\n[build.hooks]\npre = [{{ command = [\"regen-test-hook\"] }}]\n",
        fs::read_to_string(root.path().join("regen.toml")).unwrap()
    );
    fs::write(root.path().join("regen.toml"), config).unwrap();
    index_source(root.path(), "title: hello\n").unwrap();
    assert!(!root.path().join(".regen-stage").exists());
    assert!(!root.path().join(".regen-previous").exists());
}

#[test]
fn implicit_null_navigation_stays_on_its_key_instead_of_the_next_field() {
    let index = SourceIndexer::new("empty:\nnext: value\n").run().unwrap();
    let empty = node(&index, &[key("empty")]);
    assert_eq!(empty.kind, NodeKind::Scalar);
    assert_eq!(empty.value, position(1, 1));
    assert_eq!(node(&index, &[key("next")]).value, position(2, 7));
}
