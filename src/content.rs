//! Translation inventory, page schema, and deployment-independent routes.
//!
//! Validate the complete content layout before rendering: every locale must have
//! one homepage and the same page IDs, while slugs may differ by translation.
//! Ordered maps make template iteration stable; output installation belongs elsewhere.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::Config;
use crate::files::{PathCases, portable_path, read_text, visit_tree};
use crate::source_map::{self, SourceEntry};

/// Complete translation set, validated for cross-locale IDs and route uniqueness.
pub(crate) struct Content {
    /// All configured locales, keyed by language code.
    pub localized: BTreeMap<String, Localized>,
    /// Authored output spellings, shared with public files before any path can alias.
    pub output_cases: PathCases,
}

/// Authored content for one language.
pub(crate) struct Localized {
    /// Free-form localized values exposed to templates as `site`.
    pub site: BTreeMap<String, Value>,
    /// Pages keyed by relative YAML path without its extension, not by slug.
    pub pages: BTreeMap<String, Page>,
}

/// Input supplied to a [`PageParser`] for one page source.
///
/// `relative_path` is relative to the site's `content/` directory and uses `/`
/// separators. The text has already passed ReGen's bounded UTF-8 file read.
#[derive(Clone, Copy, Debug)]
pub struct PageInput<'a> {
    /// Portable source path, such as `en/pages/about.md`.
    pub relative_path: &'a str,
    /// Configured language code for this page.
    pub language: &'a str,
    /// Extensionless translation identity, such as `about` or `guide/intro`.
    pub id: &'a str,
    /// Authored source text.
    pub text: &'a str,
}

/// Metadata and template data returned by a [`PageParser`].
#[derive(Debug)]
pub struct ParsedPage {
    /// Localized page title, also used in navigation.
    pub title: String,
    /// Localized description made available to the selected template.
    pub description: String,
    /// Portable `.html` path relative to `templates/`.
    pub template: String,
    /// Optional route suffix; `None` uses the page ID basename.
    pub slug: Option<String>,
    /// JSON-compatible template values.
    pub data: BTreeMap<String, serde_json::Value>,
}

/// Statically supplied parser for additional page-source extensions.
///
/// Extensions are portable ASCII suffix names without a leading dot. They are
/// matched case-insensitively, and `yaml` is reserved for ReGen's stock parser.
pub trait PageParser {
    /// Return the complete extension declaration for this parser.
    fn extensions(&self) -> &'static [&'static str];

    /// Parse one bounded page source into ReGen page metadata.
    fn parse(&self, input: PageInput<'_>) -> anyhow::Result<ParsedPage>;
}

/// Resolved page metadata with an explicit extension point for template-specific data.
#[derive(Serialize)]
pub(crate) struct Page {
    /// Localized page title, also used in navigation.
    pub title: String,
    /// Localized description made available to the selected template.
    pub description: String,
    /// Portable `.html` path relative to `templates/`.
    pub template: String,
    /// Resolved route suffix; only an explicitly empty slug denotes the locale homepage.
    pub slug: String,
    /// Free-form template values without weakening the page metadata schema.
    pub data: BTreeMap<String, Value>,
    /// Portable source path relative to `content/`; dev provenance only, never
    /// part of the template context.
    #[serde(skip)]
    pub source: String,
}

fn parser_extensions(parser: Option<&dyn PageParser>) -> Result<BTreeSet<String>> {
    let mut extensions = BTreeSet::new();
    let Some(parser) = parser else {
        return Ok(extensions);
    };
    for extension in parser.extensions() {
        ensure!(
            !extension.is_empty() && !extension.contains('/'),
            "page parser extension {extension:?} must be one portable path segment"
        );
        portable_path(extension)
            .with_context(|| format!("invalid page parser extension {extension:?}"))?;
        ensure!(
            !extension.contains('.'),
            "page parser extension {extension:?} must omit the leading dot and contain no periods"
        );
        ensure!(
            !extension.eq_ignore_ascii_case("yaml"),
            "page parser extension {extension:?} conflicts with the built-in YAML parser"
        );
        let normalized = extension.to_ascii_lowercase();
        ensure!(
            extensions.insert(normalized),
            "page parser declares a duplicate extension {extension:?}"
        );
    }
    Ok(extensions)
}

impl Content {
    /// Load required locale content using the stock YAML page parser.
    pub(crate) fn load(root: &Path, config: &Config) -> Result<Self> {
        Self::load_with_parser(root, config, None)
    }

    /// Load content and retain indexed YAML entries for dev provenance.
    pub(crate) fn load_dev(
        root: &Path,
        config: &Config,
    ) -> Result<(Self, BTreeMap<String, Vec<SourceEntry>>)> {
        let mut sources = BTreeMap::new();
        let content = Self::load_with_parser_and_sources(root, config, None, Some(&mut sources))?;
        Ok((content, sources))
    }

    /// Load locale content with an optional statically supplied page parser.
    ///
    /// Returns errors for invalid layout or page metadata, unsafe paths, reserved
    /// or duplicate routes and IDs, missing homepages, and mismatched translation IDs.
    pub(crate) fn load_with_parser(
        root: &Path,
        config: &Config,
        parser: Option<&dyn PageParser>,
    ) -> Result<Self> {
        Self::load_with_parser_and_sources(root, config, parser, None)
    }

    fn load_with_parser_and_sources(
        root: &Path,
        config: &Config,
        parser: Option<&dyn PageParser>,
        mut sources: Option<&mut BTreeMap<String, Vec<SourceEntry>>>,
    ) -> Result<Self> {
        let extensions = parser_extensions(parser)?;
        let content_root = root.join("content");
        let language_codes: BTreeSet<&str> = config
            .languages
            .iter()
            .map(|language| language.code.as_str())
            .collect();
        let paths = content_files(&content_root, &language_codes)?;

        let mut localized: BTreeMap<String, Localized> = config
            .languages
            .iter()
            .map(|language| {
                (
                    language.code.clone(),
                    Localized {
                        site: BTreeMap::new(),
                        pages: BTreeMap::new(),
                    },
                )
            })
            .collect();
        let mut page_sources: BTreeMap<String, BTreeMap<String, PathBuf>> = localized
            .keys()
            .map(|code| (code.clone(), BTreeMap::new()))
            .collect();
        let mut routes: BTreeMap<String, &Path> = BTreeMap::new();
        let mut output_cases = PathCases::default();
        output_cases
            .insert("sitemap.xml")
            .expect("fixed sitemap name is portable and unique");
        output_cases
            .insert("regen-manifest.json")
            .expect("fixed manifest name is portable and distinct");
        for path in &paths {
            // The inventory guarantees portable UTF-8 paths in configured locales:
            // site.yaml or files beneath pages/. Page extensions are checked below.
            let relative = path
                .strip_prefix(&content_root)
                .expect("content_files returns descendants of content/");
            let relative_path = relative
                .to_str()
                .expect("visit_tree validates UTF-8 paths")
                .replace(std::path::MAIN_SEPARATOR, "/");
            let mut components = relative.components();
            let code = components
                .next()
                .expect("content_files excludes the content root")
                .as_os_str()
                .to_str()
                .expect("visit_tree validates UTF-8 paths");
            let locale = localized
                .get_mut(code)
                .expect("content_files validates configured locales");
            let locale_path = components.as_path();
            if locale_path == Path::new("site.yaml") {
                let text = read_text(path)?;
                index_dev_yaml(&relative_path, &text, &mut sources)?;
                let site = read_yaml_text(path, &text)?;
                locale.site = site;
                continue;
            }
            let page_path = locale_path
                .strip_prefix("pages")
                .expect("content_files validates the locale layout");
            let (id, is_yaml) = page_id(page_path, &extensions)
                .with_context(|| format!("invalid content file {}", path.display()))?;
            if let Some(previous) = page_sources
                .get_mut(code)
                .expect("content_files validates configured locales")
                .insert(id.clone(), path.clone())
            {
                bail!(
                    "{} and {} have duplicate extensionless page ID {:?}",
                    previous.display(),
                    path.display(),
                    id
                );
            }
            let page = read_page(
                path,
                &id,
                is_yaml,
                parser,
                code,
                &relative_path,
                &mut sources,
            )?;
            validate_page(&page).with_context(|| format!("invalid page {}", path.display()))?;

            if code == config.site.default_language
                && let Some(first) = page.slug.split('/').next()
            {
                ensure!(
                    !["assets", "sitemap.xml", "regen-manifest.json"]
                        .iter()
                        .any(|reserved| first.eq_ignore_ascii_case(reserved))
                        && !language_codes
                            .iter()
                            .any(|code| first.eq_ignore_ascii_case(code)),
                    "{}: slug {:?} conflicts with a reserved root namespace",
                    path.display(),
                    page.slug
                );
            }
            let page_route = route(code, &config.site.default_language, &page.slug);
            output_cases
                .insert(&format!("{}index.html", page_route.trim_start_matches('/')))
                .with_context(|| format!("invalid output path for {}", path.display()))?;
            match routes.entry(page_route) {
                Entry::Vacant(entry) => {
                    entry.insert(path);
                }
                Entry::Occupied(entry) => {
                    bail!(
                        "{} and {} have the same route {:?}",
                        entry.get().display(),
                        path.display(),
                        entry.key()
                    );
                }
            }
            locale.pages.insert(id, page);
        }

        // Config::load validates the default against the same language list
        // used to populate localized, whose entries are never removed.
        let default_locale = &localized[&config.site.default_language];
        for (code, locale) in &localized {
            let homepages = locale
                .pages
                .values()
                .filter(|page| page.slug.is_empty())
                .count();
            ensure!(
                homepages == 1,
                "content/{code}/pages must contain exactly one empty-slug homepage; found {homepages}"
            );
            if locale.pages.keys().ne(default_locale.pages.keys()) {
                let missing: Vec<&str> = default_locale
                    .pages
                    .keys()
                    .filter(|id| !locale.pages.contains_key(*id))
                    .map(String::as_str)
                    .collect();
                let additional: Vec<&str> = locale
                    .pages
                    .keys()
                    .filter(|id| !default_locale.pages.contains_key(*id))
                    .map(String::as_str)
                    .collect();
                bail!(
                    "content/{code}/pages IDs do not match default language {:?}; missing: {missing:?}; additional: {additional:?}",
                    config.site.default_language
                );
            }
        }
        Ok(Self {
            localized,
            output_cases,
        })
    }
}

/// Form a trailing-slash route from validated codes and slugs, without the base path.
pub(crate) fn route(code: &str, default: &str, slug: &str) -> String {
    match (code == default, slug.is_empty()) {
        (true, true) => "/".to_owned(),
        (true, false) => format!("/{slug}/"),
        (false, true) => format!("/{code}/"),
        (false, false) => format!("/{code}/{slug}/"),
    }
}

/// Validate directories as well as files so empty or misspelled locales cannot vanish.
fn content_files(content_root: &Path, expected: &BTreeSet<&str>) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut found = BTreeMap::new();
    // Parent-before-child traversal establishes each locale before recording its
    // required entries; empty directories remain visible to layout validation.
    visit_tree(content_root, false, |entry| {
        let path = entry.path();
        match entry.depth() {
            1 => {
                ensure!(
                    entry.file_type().is_dir(),
                    "{}: content/ may contain only configured language directories",
                    path.display()
                );
                let name = entry
                    .file_name()
                    .to_str()
                    .expect("visit_tree validates UTF-8 names");
                let code = expected.get(name).with_context(|| {
                    format!("{}: language {name:?} is not configured", path.display())
                })?;
                found.insert(*code, (false, false));
            }
            2 => {
                let code = path
                    .parent()
                    .expect("depth-two entries have a locale parent")
                    .file_name()
                    .expect("locale parents have a name")
                    .to_str()
                    .expect("visit_tree validates UTF-8 names");
                let (has_site, has_pages) = found
                    .get_mut(code)
                    .expect("visit_tree visits validated locales before their children");
                match entry
                    .file_name()
                    .to_str()
                    .expect("visit_tree validates UTF-8 names")
                {
                    "site.yaml" if entry.file_type().is_file() => *has_site = true,
                    "pages" if entry.file_type().is_dir() => *has_pages = true,
                    _ => bail!(
                        "{}: each language directory accepts only site.yaml and pages/",
                        path.display()
                    ),
                }
            }
            _ => {}
        }
        if entry.file_type().is_file() {
            paths.push(entry.into_path());
        }
        Ok(())
    })?;
    for code in expected {
        let (has_site, has_pages) = found.get(code).with_context(|| {
            format!(
                "{}: missing configured language directory {code:?}",
                content_root.display()
            )
        })?;
        ensure!(
            *has_site,
            "{}: missing required site.yaml",
            content_root.join(code).display()
        );
        ensure!(
            *has_pages,
            "{}: missing required pages/ directory",
            content_root.join(code).display()
        );
    }
    Ok(paths)
}

/// Derive translation identity from the source path, independently of localized slugs.
fn page_id(path: &Path, extensions: &BTreeSet<String>) -> Result<(String, bool)> {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .context("page file extension must be valid UTF-8")?;
    let normalized = extension.to_ascii_lowercase();
    let is_yaml = normalized == "yaml";
    ensure!(
        is_yaml || extensions.contains(&normalized),
        "unsupported page extension .{extension}; use .yaml or a declared parser extension"
    );

    let mut id = String::new();
    for component in path.components() {
        let segment = component
            .as_os_str()
            .to_str()
            .expect("page paths come from visit_tree's validated UTF-8 paths");
        if !id.is_empty() {
            id.push('/');
        }
        id.push_str(segment);
    }
    id.truncate(id.len() - extension.len() - 1);
    portable_path(&id).context("page ID must be a portable relative path")?;
    Ok((id, is_yaml))
}

fn read_page(
    path: &Path,
    id: &str,
    is_yaml: bool,
    parser: Option<&dyn PageParser>,
    language: &str,
    relative_path: &str,
    sources: &mut Option<&mut BTreeMap<String, Vec<SourceEntry>>>,
) -> Result<Page> {
    let text = read_text(path)?;
    if is_yaml {
        index_dev_yaml(relative_path, &text, sources)?;
    }
    let source = if is_yaml {
        read_yaml_page(path, &text)?
    } else {
        let parser = parser.expect("validated custom extensions require a registered parser");
        parser
            .parse(PageInput {
                relative_path,
                language,
                id,
                text: &text,
            })
            .with_context(|| format!("cannot parse page {}", path.display()))?
    };
    Ok(resolve_page(source, id, relative_path))
}

fn index_dev_yaml(
    relative_path: &str,
    text: &str,
    sources: &mut Option<&mut BTreeMap<String, Vec<SourceEntry>>>,
) -> Result<()> {
    if let Some(sources) = sources.as_deref_mut() {
        let file = format!("content/{relative_path}");
        let entries = source_map::index_yaml(&file, text)?;
        sources.insert(file, entries);
    }
    Ok(())
}

/// Deserialize authored metadata separately so only an omitted slug uses the filename.
fn read_yaml_page(path: &Path, text: &str) -> Result<ParsedPage> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PageSource {
        title: String,
        description: String,
        template: String,
        #[serde(default, deserialize_with = "deserialize_slug")]
        slug: Option<String>,
        #[serde(default)]
        data: BTreeMap<String, Value>,
    }

    // Deserializing a present value as String keeps YAML null invalid; Option's
    // usual deserializer would incorrectly treat null as an omitted field.
    fn deserialize_slug<'de, D>(deserializer: D) -> std::result::Result<Option<String>, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(deserializer).map(Some)
    }

    let source: PageSource = read_yaml_text(path, text)?;
    Ok(ParsedPage {
        title: source.title,
        description: source.description,
        template: source.template,
        slug: source.slug,
        data: source.data,
    })
}

fn resolve_page(source: ParsedPage, id: &str, relative_path: &str) -> Page {
    Page {
        title: source.title,
        description: source.description,
        template: source.template,
        slug: source.slug.unwrap_or_else(|| {
            id.rsplit('/')
                .next()
                .expect("validated page IDs contain a basename")
                .to_owned()
        }),
        data: source.data,
        source: relative_path.to_owned(),
    }
}

fn validate_page(page: &Page) -> Result<()> {
    portable_path(&page.template).context("template must be a portable relative path")?;
    ensure!(
        Path::new(&page.template)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("html")),
        "template must have the .html extension"
    );
    if !page.slug.is_empty() {
        portable_path(&page.slug).context("slug must be empty or a portable relative path")?;
    }
    Ok(())
}

fn read_yaml_text<T: DeserializeOwned>(path: &Path, text: &str) -> Result<T> {
    // Keep the parser's default document and alias resource limits. Includes
    // and other unsupported tags are errors, never filesystem or network reads.
    let options = serde_saphyr::options! {
        duplicate_keys: serde_saphyr::DuplicateKeyPolicy::Error,
        reject_unsupported_tags: true,
    };
    serde_saphyr::from_str_with_options(text, options)
        .with_context(|| format!("invalid YAML in {}", path.display()))
}
