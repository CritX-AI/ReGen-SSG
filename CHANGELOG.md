# Changelog

## 1.3.0

- Final planned `regen-ssg` crate release. ReGen 1.x is no longer actively maintained, and the README now opens with that notice. Development has moved to [ReGen 2](https://github.com/CritX-AI/ReGen), a separate project that is not a drop-in `regen-ssg` upgrade; 1.x remains an option for a simple YAML/Tera static site generator.
- Move the repository to `CritX-AI/ReGen-SSG`: the crate and VS Code extension metadata, README and documentation badges, release, CI and security links, generated source links and the container publication guard name it.
- Run CI verification for pull requests into `main`, in a per-pull-request concurrency group that never displaces queued main runs; container image checks still run after merge.
- Move the documentation to `https://regen.critx.ai/legacy/`; CI builds and checks the documentation artifact for that URL.
- Make the dev tests and real-Caddy smoke deterministic on every CI platform: replace watched files atomically, keep the socket fixture below the macOS path limit, scope a Unix-only test import, stop the system Caddy service the CI package starts, accept a repeated failure while Windows directory metadata lags, read dev output until exit, and give source-map CLI tests canonical temporary directories.
- Replace the bundled CritX logo with the current CritX R1 symbol under the same separate licence notice; rename the README's release section to “Release statement”; the showcase and the documentation footer no longer link critx.ai pages other than this guide.
- Give the documentation one reading width: text, code, tables, figures, disclosures and the homepage and architecture explorers share the same 70ch column.
- Keep the aarch64 Linux binary loadable with glibc 2.35: Rust 1.99's weak `pidfd_spawnp`/`pidfd_getpid` references became a hard glibc 2.39 requirement when GNU ld linked on Ubuntu 24.04, which broke the arm64 container. Build it on Ubuntu 22.04, document the glibc 2.35 floor, and fail CI whenever a Linux binary hard-requires glibc newer than the container's 2.36.
- Add `regen dev`: watch site inputs, rebuild source-annotated output into `.regen-dev/output` and serve it through a Caddy child bound to `127.0.0.1` with live reload, an error overlay that keeps the last good build, JSON events and stdin shutdown control.
- Add Chromium and Firefox Manifest V3 extensions: Ctrl+Click opens the YAML line behind rendered text and Alt+Click opens the template line and column of an element; modifiers and the editor URL are configurable.
- Add a dependency-free VS Code extension that starts and stops the dev server and opens files through a `vscode://critx.regen-ssg/open` handler limited to `content/` and `templates/` of sites in trusted workspace folders.
- Add `serve_dev`, `DevOptions` and `DevEvent` to the Rust API; existing build APIs, `dist/` and `review/` output are unchanged.
- Add deterministic extension packaging with closed manifest checks and a real-Caddy dev smoke script.
- Resolve the dev smoke fixture's temporary root before invoking the strict source reader, including macOS `/var` aliases; retain symlink rejection in the renderer.
- Wait for a successful initial dev build before starting Caddy; preserve a visible, stoppable editor failure state and recover when valid source is saved.
- Reject unsafe dev control paths before filesystem side effects, and exclude dev provenance from native examples and Cargo source inventories.
- Keep provenance tied to the YAML bytes actually rendered; handle escaped Tera strings and HTML comments/raw-text elements without corrupting source annotations or injection.
- Preserve Unicode source columns in VS Code/VSCodium, handle stale open requests and process startup/unload errors, validate inspector modifier settings, and raise source-label text contrast.
- Resolve script-split headings through their authored ancestor's exact YAML value instead of falling back to the page file, without borrowing unrelated neighbouring text.
- Keep content and template inspector modes separate: bind direct text lookups to their actual YAML origin during rendering, including aliases and repeated navigation labels; otherwise require unique whole YAML matches. Require valid template annotations for template navigation, remove fabricated page/line fallbacks, and highlight unavailable sources in gray without navigating or activating the page.
- Add **ReGen: Switch Content Language** and **ReGen: Compare Content Languages** in VS Code/VSCodium, with a labeled language status control, editor-title actions and context menus. Select the same typed YAML key/index path using current unsaved buffers; compare selected languages in editable side-by-side groups while retaining source focus and reusing visible counterparts. Missing or invalid counterparts are reported instead of guessed.
- Add the read-only `regen source-map` command and `index_source` Rust API for bounded YAML structural indexing; no build hooks, content writes or generated output.
- Include all three deterministic extension archives in release candidates and checksums, with Node/Caddy verification gates and documented VSCodium installation.
- Refine ReGen's existing animated copper-and-silver wordmark and monogram with a brighter teal signal, updated reading surfaces, Chakra Petch headings and Manrope prose. Preserve the recognizable artwork and motion concept, static reduced-motion and high-contrast print projections, and separately replaceable CritX branding; retain complete font licenses and file provenance.
- Refresh the pinned Rust toolchain to 1.99.1, YAML parsers to 2.0.0, SHA2 to 0.11.1, HTML regression parser to 0.29.0, compatible direct dependencies, CI runtimes/actions and container digests. Preserve hexadecimal asset/manifest hashes. The known transitive rkyv advisory remains explicitly disclosed in the security policy, not suppressed or claimed fixed.
- Exclude private design context, local assistant state and dev-runtime output from source packages and staged-source verification, including explicitly listed or force-staged files. Include supplemental dependency notice provenance in source archives and retain the borrowed sonic-rs license set without treating incomplete upstream MIT notices as resolved.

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
