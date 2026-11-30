# User guide

YAML for the words. [Tera](https://keats.github.io/tera/#template) for the HTML. `regen build` for the repetitive bits.

## Start with a site

Start with the [Cargo quickstart](../README.md#quickstart). This guide picks up with a site folder containing `regen.toml`, content and templates. For other installation methods and the optional example archive, see [Distribution](releasing.md).

## Build and preview

From your site directory, run `regen build` after editing. The default `release` profile writes `dist/`; `regen build --profile dev` writes unminified output to `review/`.

For a final review without replacing `dist/`, use the [selected release profile in review mode](reference.md#review-the-final-profile). See the [command reference](reference.md#command-line) for overrides.

<details id="preview-locally-with-caddy">
<summary>Preview locally with Caddy</summary>

[Install Caddy](https://caddyserver.com/docs/install), then run from the site directory:

```sh
caddy file-server --root dist --listen 127.0.0.1:8000
```

Open `http://127.0.0.1:8000/`. Use `--root review` for a review build. Set `site.base_url` to that URL before building; switch it back for [deployment](deployment.md).

</details>

## Live editing

`regen dev` watches `regen.toml`, `content/`, `templates/`, `assets/` and `public/`, rebuilds into `.regen-dev/output/` and serves it with [Caddy](https://caddyserver.com/docs/install) on `http://127.0.0.1:8000/`. Pages reload after each successful build. A failed rebuild keeps the last good page and shows the error at the bottom of the window. If the first build fails, ReGen keeps watching and starts Caddy after you fix the source and a build succeeds.

```sh
regen dev --site my-site
```

Add the **ReGen Dev Inspector** browser extension (Chromium or Firefox) and click straight into your sources, much like SyncTeX for documents:

- **Ctrl+Click** text with a render-time YAML binding, or text/attributes that uniquely match a whole YAML value, to open its content source.
- **Alt+Click** an element to open the template line and column of its annotated start tag, including base templates, includes and macros.

The requested source is highlighted in blue when available and gray when unavailable. An unavailable source opens nothing: Ctrl never falls back to a page file or template, and Alt never invents a template location. Modifier-clicks do not activate the page's links or controls; ordinary clicks retain their normal behavior.

Files open in VS Code through the **ReGen** extension, whose **ReGen: Start Dev Server** command runs the same server for a site in your trusted workspace. For VSCodium, change the inspector's Editor URL scheme from `vscode://` to `vscodium://`, retaining the path and placeholders. Other editors work through their own editor URL, for example `vscode://file/{absolute}:{line}:{column}`.

<details>
<summary>Install the extensions and know the limits</summary>

Use the versioned archives and installation steps in [Distribution](releasing.md#editor-and-browser-extensions). To package a source checkout instead, run `python3 scripts/package_extensions.py`; the archives land in `target/extensions/`. The inspector only runs on `127.0.0.1` and `localhost` pages that carry ReGen's dev source block.

- **Dev output is not your site.** Dev pages carry `data-regen-template` and supported `data-regen-content` bindings, an embedded source index with the absolute site path and the reload script. They use the loopback base URL. Never deploy `.regen-dev/`; build `dist/` with `regen build`, and add `.regen-dev/` to `.gitignore`.
- **Mapping is conservative.** A sole direct text lookup such as `<a>{{ lang.nav.about }}</a>` binds to its actual YAML value during rendering, including aliases and repeated labels. Dotted keys, quoted key indexes and numeric indexes are supported. Constructed values without an authored origin are unavailable. Where there is no explicit binding, the inspector compares whitespace-normalized text and attributes with unique whole YAML values; partial, duplicate or missing matches are unavailable rather than guessed. Filters and joined expressions may therefore have no content target. Script-generated text spans can inherit their nearest annotated ancestor's binding; textless graphics cannot. Template navigation uses the nearest annotated ancestor for dynamic tags and markup inserted with `safe`; without an annotation it is unavailable.
- **One builder at a time.** `regen dev` holds the site's `.regen-stage` lock while it rebuilds, so a concurrent `regen build` fails rather than racing it. Build hooks do not run in dev builds.

</details>

### Switch content language

In VS Code or VSCodium, place the cursor on a field in `content/<language>/site.yaml` or a localized `pages/**/*.yaml` file. The status bar shows the current language and **Content languages / Switch / Compare**. Click it to choose an action:

- **Switch Content Language** opens the selected language's version in the current editor group.
- **Compare Content Languages** lets you select one or more other languages and opens their counterparts in editable side-by-side groups, keeping focus on the original. Already-visible counterparts reuse their groups. Use the editor's standard layout controls if you prefer stacked groups.

Both commands are also available from the Command Palette, editor title and editor context menu. For a DE/EN comparison, select a field in the German file, choose **Compare Content Languages**, check English and confirm.

The extension selects the same site/page file and exact YAML key/index path, not the original line number. Nested mappings and lists work, including a caret just after a value. Source and target positions use their current unsaved buffers; nothing is saved, translated or created. Comparison is a one-time navigation, not automatic cursor synchronization.

Keys must match across languages. List entries correspond by numeric index, so keep their ordering aligned; the commands do not infer identity from translated text or an `id` field. Missing files or keys, invalid YAML, and sites with no other configured language produce a warning instead of an unrelated jump. Cancelling the language picker leaves the editor unchanged.

Language actions need the 1.3.0 extension and executable in a trusted local workspace, but no running dev server, browser extension or Caddy. Templates are shared rather than localized. The [read-only YAML source index](reference.md#read-only-yaml-source-index) runs only when you invoke a language command.


## Site layout

```text
regen.toml              site URL, languages and optional build settings
content/
  en/
    site.yaml           shared English strings
    pages/index.yaml    English home page
  de/
    site.yaml           shared German strings
    pages/index.yaml    German home page
templates/              Tera HTML templates
assets/                 hashed files, optionally minified — optional
public/                 unchanged, stable-path files — optional
dist/                   release output (review/ for review builds)
```

**Words → `content/`. Layout → `templates/`. Files → `assets/` or `public/`.** Rebuild after editing; hand-edited output won't survive. Browse the [bilingual example](../examples/minimal) and its [English](https://regen.critx.ai/legacy/guide/poem/) / [German](https://regen.critx.ai/legacy/guide/poem/de/) results.

## Localized YAML

Create a page such as `content/en/pages/about.yaml`:

```yaml
title: About
description: A short introduction.
template: page.html
data:
  paragraphs:
    - A small site with explicit content and templates.
```

**Same relative filename, same translated page.** An omitted `slug` uses the YAML filename without `.yaml`; set it explicitly to localize or nest the URL.

```text
en/pages/about.yaml  → slug omitted → /about/
de/pages/about.yaml  → slug: ueber → /de/ueber/
```

Every language needs the same page IDs and one home page with `slug: ""`; missing translations fail. `title`, `description` and `template` are required. `slug` is an optional string, not `null`; `data` is a mapping and defaults to `{}`.

Put shared localized strings in each language's `site.yaml` (or `{}` when empty). Use [portable ASCII filenames](reference.md#paths-and-filenames) with consistent case; Unicode is welcome in the text.

<details>
<summary>Nested pages and rejected inputs</summary>

- `pages/projects/one.yaml` has ID `projects/one` but defaults to slug `one`. Match the full ID in every language; use `slug: projects/one` for a nested URL.
- Slugs can contain `/`. Routes always end in `/` and produce an `index.html`.
- `index.yaml` is not special: without a slug it produces `/index/`. Keep `slug: ""` on the home page.

See [content and route rules](reference.md#content-and-routes) for path restrictions, YAML validation and collision checks.

</details>

## Tera templates

Render page data in `templates/page.html`:

```html
<h1>{{ page.title }}</h1>
{% for paragraph in page.data.paragraphs %}
<p>{{ paragraph }}</p>
{% endfor %}
```

Use [template inheritance](../examples/minimal/templates) for the document shell; start with the example's `base.html`.

<details>
<summary>Template context and prefixed URLs</summary>

These values describe the content being rendered and the current build:

| Value | Contents |
| --- | --- |
| `project` | Global `[site]` configuration |
| `site` | Current language's `site.yaml` |
| `page` | Page fields and `data` |
| `build` | Selected `profile` name and `review` boolean |
| `language` | `code`, `name`, `direction` |
| `navigation` | Current language's pages: `id`, `title`, `path`, `url` |
| `alternates` | This page's translations: `code`, `name`, `path`, `url`, `direction` |

Use these URL values instead of hardcoding the domain or hosting prefix:

| Value | Use |
| --- | --- |
| `site_root` | Home and public files: `{{ site_root }}robots.txt` |
| `current_path` | Current root-relative route |
| `canonical_url` | Absolute page URL |
| `asset_base` | Hashed assets: `{{ asset_base }}/site.css` |

URLs, navigation and alternates include the hosting prefix. `site_root` ends in `/`; `asset_base` does not. ReGen does not rewrite hardcoded HTML/CSS URLs. Templates supply canonical and hreflang tags.

Tera supports includes, components, filters and HTML autoescaping. ReGen's `group_by` sorts keys and preserves input order within groups; no time/random functions are registered.

`safe` bypasses escaping: use it only for trusted HTML. HTML escaping does not secure JavaScript, CSS or arbitrary URLs. See [trust boundaries](../SECURITY.md#runtime-trust-boundaries).

</details>

## Assets and output

Put CSS, scripts and images in `assets/`, then link them with `{{ asset_base }}`. ReGen keeps relative paths under one content-hashed directory; any asset change updates that directory's URL. Use `public/` for unchanged files at stable paths, such as `robots.txt`.

Release builds compact-print CSS when CSS support is compiled in. HTML and JavaScript processing are opt-in. [Regression checks](reference.md#regression-checks) run automatically for unsafe minification and can be configured per profile.

Set the URL and languages in `regen.toml` using the [configuration reference](reference.md#configuration). ReGen also generates a sitemap and an ownership manifest. Publish the output directory, not the source files.

[Choose output settings](reference.md#output-and-optimization) · [Explore the architecture](architecture.md) · [Deploy the result](deployment.md)
