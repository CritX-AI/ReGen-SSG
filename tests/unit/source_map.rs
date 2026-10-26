//! Dev provenance: exact template positions, YAML scalar positions and injection.

use super::{
    PageSource, SourceEntry, annotate_template, index_yaml, inject, new_content_registry,
    register_content_helper, update_content_registry,
};
use tera::{Context, Tera, Value};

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

fn content_template(source: &str, site_yaml: &str, page_yaml: &str) -> (Tera, Context) {
    let site: serde_json::Value = serde_saphyr::from_str(site_yaml).unwrap();
    let page: serde_json::Value = serde_saphyr::from_str(page_yaml).unwrap();
    let mut context = Context::new();
    context.insert_value("site", Value::from_serializable(&site));
    context.insert_value("page", Value::from_serializable(&page));
    let registry = new_content_registry();
    update_content_registry(
        &registry,
        context.get("site").unwrap(),
        context.get("page").unwrap(),
        &index_yaml("content/de/site.yaml", site_yaml).unwrap(),
        &index_yaml("content/de/pages/index.yaml", page_yaml).unwrap(),
    );
    let mut tera = Tera::new();
    register_content_helper(&mut tera, registry);
    tera.add_raw_template("page.html", &annotate_template("page.html", source))
        .unwrap();
    (tera, context)
}

#[test]
fn transformed_mixed_and_raw_text_do_not_claim_a_direct_content_origin() {
    let (tera, context) = content_template(
        "<script>const label = '{{ site.label }}';</script><p>{{ site.label | upper }}</p><em>Hello {{ site.label }}</em><p>{{ site['label'] ~ '!' }}</p>",
        "label: world\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    assert!(!rendered.contains("data-regen-content"));
    assert!(rendered.contains(">WORLD</p>"));
    assert!(rendered.contains(">Hello world</em>"));
}

#[test]
fn quoted_attribute_text_does_not_hide_the_actual_content_origin() {
    let (tera, context) = content_template(
        "<a title=\"x data-regen-content=y\">{{ site.label }}</a>",
        "label: example\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    assert!(rendered.contains("data-regen-content=\"content/de/site.yaml:1:8\""));
}

#[test]
fn author_content_bindings_are_preserved_without_confusing_other_attributes() {
    let (tera, context) = content_template(
        "<a data-regen-content=\"authored:2:3\">{{ site.label }}</a><a data-regen-content >{{ site.label }}</a><a xdata-regen-content=x data-regen-content-extra=y>{{ site.label }}</a>",
        "label: example\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    assert!(rendered.contains("data-regen-content=\"authored:2:3\">example</a>"));
    assert!(rendered.contains("data-regen-content >example</a>"));
    assert!(rendered.contains(
        "data-regen-content-extra=y data-regen-content=\"content/de/site.yaml:1:8\">example</a>"
    ));
}

#[test]
fn incomplete_or_indirect_elements_cannot_manufacture_content_provenance() {
    for source in [
        "<p/>{{ site.label }}</p>",
        "<p >{{ site.label }} text</p>",
        "<p>{{ site.label }}</em>",
        "<p>{{ site.label }}</p-extra>",
        "<p>{{",
        "<p>{{ site['unclosed }}",
        "<p>{{ site[missing] }}</p>",
        "<p>{{ site[-] }}</p>",
        "<p>{{ site['label' }}</p>",
        "<p>{{ site. }}</p>",
        "<p>{{ 1 }}</p>",
        "<p>{{ label }}</p>",
    ] {
        let annotated = annotate_template("page.html", source);
        assert!(!annotated.contains("data-regen-content"), "{annotated}");
    }
}

#[test]
fn spaced_and_escaped_direct_lookups_keep_the_exact_origin() {
    let (tera, context) = content_template(
        "<p > \n{{ site . _label2 }} \n</P >\
         <a>{{ site[ \"a\\\"b\" ] }}</a>\
         <a>{{ site.items[ 0 ] }}</a>\
         <a>{{ site.items[-1] }}</a>",
        "_label2: first\n'a\"b': second\nitems: [third, fourth]\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    for location in ["1:10", "2:8", "3:9"] {
        assert!(
            rendered.contains(&format!(
                "data-regen-content=\"content/de/site.yaml:{location}\""
            )),
            "{rendered}"
        );
    }
    assert!(rendered.contains("data-regen-content=\"\">fourth</a>"));
}

#[test]
fn private_helper_cannot_invent_a_location_for_scalar_or_invalid_arguments() {
    let (tera, context) = content_template(
        "{{ __regen_content(parent=site.label, key='x') }}",
        "label: example\n",
        "{}",
    );
    assert_eq!(tera.render("page.html", &context).unwrap(), "");
    for expression in [
        "{{ __regen_content(key='label') }}",
        "{{ __regen_content(parent=site, key=42) }}",
    ] {
        let (tera, context) = content_template(expression, "label: example\n", "{}");
        assert!(tera.render("page.html", &context).is_err());
    }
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
fn escaped_tera_quotes_do_not_expose_markup_to_annotation() {
    let source = r#"{{ "escaped \" }} <div>" }}<p>ok</p>"#;
    assert_eq!(
        annotate_template("t.html", source),
        format!(
            "{}<p{}>ok</p>",
            r#"{{ "escaped \" }} <div>" }}"#,
            attribute("t.html", 1, 28)
        )
    );
}

#[test]
fn raw_text_closing_names_require_a_tag_boundary() {
    let source = r#"<script>"</scripture><b>raw</b>"</script><p>after</p>"#;
    assert_eq!(
        annotate_template("t.html", source),
        format!(
            r#"<script{}>"</scripture><b>raw</b>"</script><p{}>after</p>"#,
            attribute("t.html", 1, 1),
            attribute("t.html", 1, 42)
        )
    );
}

#[test]
fn plaintext_contents_are_not_annotated_as_markup() {
    let source = "<plaintext><p>raw</p>";
    assert_eq!(
        annotate_template("t.html", source),
        format!("<plaintext{}><p>raw</p>", attribute("t.html", 1, 1))
    );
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
fn aliases_and_repeated_loop_labels_keep_their_authored_content_origins() {
    let (tera, context) = content_template(
        "{% set lang = site.lang %}<a>{{ lang.nav.about }}</a><a>{{ lang.nav.connect }}</a><p>{{ site.other.about }}</p>{% for item in site.items %}<span>{{ item.title }}</span>{% endfor %}",
        "lang:\n  nav:\n    about: Über mich\n    connect: Vernetzen\nother:\n  about: Über mich\nitems:\n  - title: Über mich\n  - title: Über mich\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    for (location, text) in [
        ("3:12", "Über mich"),
        ("4:14", "Vernetzen"),
        ("6:10", "Über mich"),
        ("8:12", "Über mich"),
        ("9:12", "Über mich"),
    ] {
        assert!(rendered.contains(&format!(
            "data-regen-content=\"content/de/site.yaml:{location}\">{text}</"
        )));
    }
}

#[test]
fn equal_runtime_values_do_not_borrow_an_unrelated_yaml_location() {
    let (tera, mut context) = content_template(
        "<a>{{ site.label }}</a><a>{{ page.title }}</a><a>{{ shadow.label }}</a>",
        "label: same\n",
        "title: same\n",
    );
    context.insert_value(
        "shadow",
        Value::from_serializable(&serde_json::json!({"label": "same"})),
    );
    let rendered = tera.render("page.html", &context).unwrap();
    assert!(rendered.contains("data-regen-content=\"content/de/site.yaml:1:8\">same</a>"));
    assert!(rendered.contains("data-regen-content=\"content/de/pages/index.yaml:1:8\">same</a>"));
    assert!(rendered.contains("data-regen-content=\"\">same</a>"));
}

#[test]
fn quoted_keys_cannot_collide_with_nested_keys_or_sequence_indexes() {
    let (tera, context) = content_template(
        r#"<a>{{ site["a.b"] }}</a><a>{{ site.a.b }}</a><a>{{ site['items[0]'] }}</a><a>{{ site.items[0] }}</a><a>{{ site["0"] }}</a><a>{{ site["über mich"] }}</a>"#,
        "\"a.b\": same\na:\n  b: same\n\"items[0]\": same\nitems: [same]\n\"0\": same\n\"über mich\": same\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    for location in ["1:8", "3:6", "4:13", "5:9", "6:6", "7:14"] {
        assert!(
            rendered.contains(&format!(
                "data-regen-content=\"content/de/site.yaml:{location}\">same</a>"
            )),
            "{rendered}"
        );
    }
}

#[test]
fn alias_keys_do_not_impersonate_a_literal_wildcard_key() {
    let (tera, context) = content_template(
        r#"<a>{{ site["*"] }}</a><a>{{ site.mapped }}</a>"#,
        "\"*\": same\nanchor: &name mapped\n*name : same\n",
        "{}",
    );
    let rendered = tera.render("page.html", &context).unwrap();
    assert!(rendered.contains("data-regen-content=\"content/de/site.yaml:1:6\">same</a>"));
    assert!(rendered.contains("data-regen-content=\"\">same</a>"));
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
fn yaml_index_reports_root_scalars_and_parse_errors() {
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

#[test]
fn injection_ignores_comments_and_raw_text_when_finding_body() {
    let source = PageSource {
        format: 1,
        root: "/site",
        page: "content/en/pages/a.yaml".into(),
        template: "templates/page.html".into(),
        site: "content/en/site.yaml".into(),
        entries: Vec::new(),
    };
    let html = "<body>x</body><!-- </body> --><script>const marker = '</body>';</script>";
    let injected = inject(html, &source);
    let marker = injected.find("<script type=\"application/json\"").unwrap();
    assert_eq!(&injected[..marker], "<body>x");
    assert!(injected.contains("</body><!-- </body> --><script>"));

    let fragment = inject("<div></bodyguard>", &source);
    let marker = fragment.find("<script type=\"application/json\"").unwrap();
    assert_eq!(&fragment[..marker], "<div></bodyguard>");

    let raw_fragment = "<body><script>const marker = '</body>';";
    let raw_injected = inject(raw_fragment, &source);
    let marker = raw_injected
        .find("<script type=\"application/json\"")
        .unwrap();
    assert_eq!(&raw_injected[..marker], raw_fragment);

    let comment_fragment = "<body><!-- </body>";
    let comment_injected = inject(comment_fragment, &source);
    let marker = comment_injected
        .find("<script type=\"application/json\"")
        .unwrap();
    assert_eq!(&comment_injected[..marker], comment_fragment);

    let unterminated_tag = inject("<p", &source);
    let marker = unterminated_tag
        .find("<script type=\"application/json\"")
        .unwrap();
    assert_eq!(&unterminated_tag[..marker], "<p");
}
