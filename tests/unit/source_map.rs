//! Dev provenance: exact template positions, YAML scalar positions and injection.

use super::{PageSource, SourceEntry, annotate_template, index_yaml, inject};

fn attribute(name: &str, line: usize, column: usize) -> String {
    format!(" data-regen-template=\"templates/{name}:{line}:{column}\"")
}

#[test]
fn literal_start_tags_carry_template_line_and_character_column() {
    let source = "<!DOCTYPE html>\n<html lang=\"{{ language.code }}\">\n  <p>Grüße <b>x</b></p><br/>\n<IMG src=x>\n</html>\n";
    let annotated = annotate_template("base.html", source);
    assert_eq!(
        annotated,
        format!(
            "<!DOCTYPE html>\n<html{} lang=\"{{{{ language.code }}}}\">\n  <p{}>Grüße <b{}>x</b></p><br{}/>\n<IMG{} src=x>\n</html>\n",
            attribute("base.html", 2, 1),
            attribute("base.html", 3, 3),
            attribute("base.html", 3, 12),
            attribute("base.html", 3, 24),
            attribute("base.html", 4, 1),
        )
    );
    // Without a newline the final tag still closes the template.
    assert_eq!(
        annotate_template("a&\"<.html", "<hr>"),
        "<hr data-regen-template=\"templates/a&amp;&quot;&lt;.html:1:1\">"
    );
}

#[test]
fn tera_syntax_comments_and_raw_text_stay_unchanged() {
    let unchanged = [
        "{{ \"<b>\" ~ '}}' ~ `<i>` }}",
        "{% if a < b %}{% set x = \"<p>\" %}{% endif %}",
        "{# <div> \"unterminated #}",
        "<!-- <div> -->",
        "<!-- <div> unterminated",
        "a < b and 1<2",
        "<h{{ level }}>dynamic</h{{ level }}>",
        "{{ unterminated <div>",
        "{{ \"unterminated <div>",
    ];
    for source in unchanged {
        assert_eq!(annotate_template("t.html", source), source);
    }
    let source = "<script>if (a<b) { x = \"<div>\" }</SCRIPT><style>p>a{}</style><title><b>T</b></title><textarea><p>";
    let expected = format!(
        "<script{}>if (a<b) {{ x = \"<div>\" }}</SCRIPT><style{}>p>a{{}}</style><title{}><b>T</b></title><textarea{}><p>",
        attribute("t.html", 1, 1),
        attribute("t.html", 1, 42),
        attribute("t.html", 1, 62),
        attribute("t.html", 1, 85),
    );
    assert_eq!(annotate_template("t.html", source), expected);
}

#[test]
fn attribute_values_and_tera_inside_tags_do_not_end_the_tag() {
    let source = "<a title=\"x > y\" class='{{ \"'\" }}' {% if a > b %}data-x{% endif %}><i>i</i></a><em unterminated=\"";
    let expected = format!(
        "<a{} title=\"x > y\" class='{{{{ \"'\" }}}}' {{% if a > b %}}data-x{{% endif %}}><i{}>i</i></a><em{} unterminated=\"",
        attribute("t.html", 1, 1),
        attribute("t.html", 1, 68),
        attribute("t.html", 1, 80),
    );
    assert_eq!(annotate_template("t.html", source), expected);
    // A tag ending at end of input, and one interrupted by an unterminated Tera block.
    assert_eq!(
        annotate_template("t.html", "<p"),
        format!("<p{}", attribute("t.html", 1, 1))
    );
    assert_eq!(
        annotate_template("t.html", "<p {{ x"),
        format!("<p{} {{{{ x", attribute("t.html", 1, 1))
    );
}

fn entry(path: &str, line: usize, column: usize, text: &str) -> SourceEntry {
    SourceEntry {
        file: "content/en/pages/a.yaml".into(),
        path: path.into(),
        line,
        column,
        text: text.into(),
    }
}

#[test]
fn yaml_scalars_are_indexed_with_paths_and_exact_positions() {
    let text = "title: Plain title\ndescription: \"Quoted, text\"\ndata:\n  lines:\n    - one\n    - 'two'\n  block: |\n    first\n    second\n  nested: {a: [x, y], b: 3}\n  empty: \"\"\n  anchor: &name value\n  alias: *name\n  list: [*name, z]\n";
    let entries = index_yaml("content/en/pages/a.yaml", text).unwrap();
    assert_eq!(
        entries,
        vec![
            entry("title", 1, 8, "Plain title"),
            entry("description", 2, 14, "Quoted, text"),
            entry("data.lines[0]", 5, 7, "one"),
            entry("data.lines[1]", 6, 7, "two"),
            // Block scalars start at their first content line.
            entry("data.block", 8, 5, "first\nsecond\n"),
            entry("data.nested.a[0]", 10, 16, "x"),
            entry("data.nested.a[1]", 10, 19, "y"),
            entry("data.nested.b", 10, 26, "3"),
            entry("data.anchor", 12, 17, "value"),
            entry("data.list[1]", 14, 17, "z"),
        ]
    );
}

#[test]
fn yaml_index_reports_complex_keys_root_scalars_and_parse_errors() {
    let entries = index_yaml(
        "f",
        "a: &x k
? [k]\n: v\n*x : w\n",
    )
    .unwrap();
    let paths: Vec<_> = entries.iter().map(|entry| entry.path.as_str()).collect();
    assert_eq!(paths, ["a", "?[0]", "?", "*"]);
    let root = index_yaml("f", "just text\n").unwrap();
    assert_eq!(
        (root[0].path.as_str(), root[0].text.as_str()),
        ("", "just text")
    );
    let error = index_yaml("content/x.yaml", "a: [").unwrap_err();
    assert!(format!("{error:#}").starts_with("cannot index YAML content/x.yaml"));
}

#[test]
fn injection_escapes_markup_and_precedes_the_last_body_close() {
    let entries = [entry("title", 1, 8, "</script><b>&")];
    let source = PageSource {
        format: 1,
        root: "C:\\site",
        page: "content/en/pages/a.yaml".into(),
        template: "templates/page.html".into(),
        site: "content/en/site.yaml".into(),
        entries: entries.iter().collect(),
    };
    let html = inject("<body>x</body><!-- </BODY> -->\n</BODY>\n", &source);
    let (before, after) = html
        .split_once("<script type=\"application/json\"")
        .unwrap();
    assert_eq!(before, "<body>x</body><!-- </BODY> -->\n");
    assert!(after.ends_with("<script src=\"/__regen/client.js\" defer></script>\n</BODY>\n"));
    assert!(after.contains("\\u003c/script\\u003e\\u003cb\\u003e\\u0026"));
    assert!(!after.contains("</script><b>"));
    let json = after
        .split_once('>')
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let value: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(value["root"], "C:\\site");
    assert_eq!(value["entries"][0]["text"], "</script><b>&");
    // Documents without a body close get the block appended.
    assert!(inject("<p>fragment</p>", &source).starts_with("<p>fragment</p><script"));
}
