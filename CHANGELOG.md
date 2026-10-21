# Changelog

## 1.3.0

- Add `regen dev`: watch site inputs, rebuild source-annotated output into `.regen-dev/output` and serve it through a Caddy child bound to `127.0.0.1` with live reload, an error overlay that keeps the last good build, JSON events and stdin shutdown control.
- Add Chromium and Firefox Manifest V3 extensions: Ctrl+Click opens the YAML line behind rendered text and Alt+Click opens the template line and column of an element; modifiers and the editor URL are configurable.
- Add a dependency-free VS Code extension that starts and stops the dev server and opens files through a `vscode://critx.regen-ssg/open` handler limited to `content/` and `templates/` of sites in trusted workspace folders.
- Add `serve_dev`, `DevOptions` and `DevEvent` to the Rust API; existing build APIs, `dist/` and `review/` output are unchanged.
- Add deterministic extension packaging with closed manifest checks and a real-Caddy dev smoke script.
- Resolve the dev smoke fixture's temporary root before invoking the strict source reader, including macOS `/var` aliases; retain symlink rejection in the renderer.

## 1.2.0

- Add the statically supplied `PageParser` API for additional content formats, with the same translation, route, metadata and transactional-output checks as stock YAML.
- Add `render_document` for offline inline Tera templates with HTML-escaped JSON values and explicit trusted `safe` fragments.
- Preserve native template error causes and retain the previous output when custom input is invalid, undecodable or rejected by its parser.
- Keep the stock YAML CLI and default feature selection unchanged.
- Showcase the workflow suite and CERT documentation as consumers of ReGen's parser extension API, with links to their sites and source repositories.
- Extend parser regressions for invalid declarations, localized custom slugs, returned metadata and missing translations without replacing the installed site.
- Avoid compiling packaged source twice in the local Cargo preflight: install and smoke the archive once, then require a byte-identical publication dry-run archive.
- Make Linux filesystem-fault injection portable across legacy and `*at` syscalls, and target final asset promotion separately from the intermediate cache move; retain mandatory injection and output-preservation checks.
- Make every CI verification run retain complete native, container and documentation artifacts without automatic release or deployment; Pages publication remains a separate explicit action.
- Describe current APIs without release-introduction wording, align architecture and diagrams with parser/document extension boundaries, and prioritize reproducibility, extensibility and reliability before translation features.
- Keep whole-process diagram labels within their boxes, link the LedAlert field manual's documentation source from the showcase, and use the current CritX domain.

## 1.1.1

- Documentation: move grouped navigation from the sidebar to header panels, with hover on desktop and a raised mobile Documentation menu; make build-reference configuration headings shareable; align the CI and coverage badges; and straighten architecture routes with clearer node contrast.


## 1.1.0

- Build profiles, separate review output and tunable HTML/CSS/JavaScript minification, with enforced or warning-only regression checks.
- Opt-in pre/post-build hooks, case-preserving paths and filename-based slugs when `slug` is omitted.
- `cargo-binstall` support, downloadable bilingual examples and release-tagged containers.
- Embedded documentation search, deployment examples and source-linked architecture and dependency views.
- Broader platform, feature, packaging and release checks.

## 1.0.0

- Strict multilingual YAML + Tera generation, paired translations and localized URLs.
- Deterministic HTML/CSS output, content-addressed assets, sitemaps and hash manifests.
- Fail-first validation and staged replacement that preserves previous output on preparation failure.
- Cargo installation, six native platform archives, and self-built documentation with a bilingual example.
- CI-derived Rust line-coverage badge in the README and documentation, linked to measured results.
