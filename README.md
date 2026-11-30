> [!IMPORTANT]
> **ReGen 1.x is no longer actively maintained.** Development has moved to [ReGen 2](https://github.com/CritX-AI/ReGen). This repository keeps the `regen-ssg` static site generator available for existing 1.x users.

[![ReGen logo](site/assets/regen-logo.svg)](site/assets/regen-logo.svg)

# ReGen: Reproducible Static Site Generator

[![GitHub release](https://img.shields.io/github/v/release/CritX-AI/ReGen-SSG?label=GitHub&style=flat-square)](https://github.com/CritX-AI/ReGen-SSG/releases/latest) [![crates.io release](https://img.shields.io/crates/v/regen-ssg?label=crates.io&style=flat-square)](https://crates.io/crates/regen-ssg) [![GHCR container image](https://img.shields.io/badge/GHCR-container-blue?logo=github&style=flat-square)](https://github.com/orgs/CritX-ai/packages/container/package/regen-ssg) [![CI status](https://img.shields.io/github/actions/workflow/status/CritX-AI/ReGen-SSG/build.yml?branch=main&label=CI&style=flat-square)](https://github.com/CritX-AI/ReGen-SSG/actions/workflows/build.yml) [![Rust line coverage](https://img.shields.io/endpoint?url=https%3A%2F%2Fregen.critx.ai%2Flegacy%2Fcoverage.json&style=flat-square)](https://github.com/CritX-AI/ReGen-SSG/actions/workflows/build.yml?query=branch%3Amain)

ReGen is an opinionated, battle-tested static site generator written in Rust. Black magic, with the curtains open.

Write localized YAML, add [Tera](https://keats.github.io/tera/) HTML templates, and run `regen build`. Out comes a static site, with optional HTML, CSS and JavaScript minification in Rust. Core generation stays offline.

## Release lines

**1.3.0 is the final planned `regen-ssg` crate release.** The 1.x line stays available for users who want a simple YAML/Tera static site generator, but it is no longer actively maintained.

[ReGen 2](https://github.com/CritX-AI/ReGen) continues the project as separate crates for reproducible format transformations. It is not a drop-in `regen-ssg` upgrade.

The **[documentation](https://regen.critx.ai/legacy/)** follows Goethe's "Ein Gleiches" from YAML to a German and English site. Poetry in, static files out.

Your templates, your content, your design. The bundled example gets the files in place; the look is up to you.

## Features

- **Reproducible by construction** — [Stable ordering and final-byte hashes](docs/architecture.md#reproducible-site-output) make the core build repeatable; trusted hooks and custom parsers have separate effect boundaries.
- **Your markup, your design** — Build pages from [reusable Tera templates](docs/guide.md#tera-templates), localized YAML and your own assets. Keep shared layouts in one place and give each page the data it needs.
- **Bring your own page format** — Rust applications can supply a typed [`PageParser`](docs/reference.md#additional-page-formats-rust-api); the CLI uses built-in YAML parsing.
- **Compose offline documents** — [`render_document`](docs/reference.md#standalone-document-rendering-rust-api) renders an inline Tera template with HTML-escaped JSON values.
- **Prepare, check, then install** — ReGen stages output beside the existing site, runs selected [regression checks](docs/reference.md#regression-checks) before replacement, and preserves the previous site when preparation fails.
- **Build, review, repeat** — [Profiles](docs/reference.md#profiles-and-precedence) keep development and release settings together. Preview the final settings in [separate review output](docs/reference.md#review-the-final-profile); content-hashed asset URLs handle changed files.
- **Minify with a second opinion** — Tune the [native minifiers](docs/reference.md#minifier-controls), then compare their output with [Rust regression checks](docs/reference.md#regression-checks). Risky processing enables checks by default; choose enforced checks, warnings or an explicit opt-out.
- **Automate the chores** — Opt-in [build hooks](docs/reference.md#trusted-build-hooks) run trusted commands before generation and after success or failure. Prepare inputs, run your own checks or connect the build to CI.
- **Click through to your sources** — [`regen dev`](docs/guide.md#live-editing) rebuilds and live-reloads through Caddy. With the browser and VS Code extensions, Ctrl+Click opens a matching YAML value and Alt+Click opens an annotated template location. Unavailable sources are highlighted in gray instead of opening an unrelated file.
- **Translations that travel together** — Write each language's content separately, then connect translations by page ID. ReGen builds [localized routes, navigation and language links](docs/guide.md#localized-yaml), catching missing pages before they reach readers. In VS Code or VSCodium, [switch or compare the current YAML element across languages](docs/guide.md#switch-content-language) through the labeled status-bar control, with editable side-by-side counterparts.

## Quickstart

With [Rust](https://rustup.rs/) and a native linker installed:

```sh
cargo install regen-ssg --version 1 --locked
```

Download the [minimal example ZIP](https://github.com/CritX-AI/ReGen-SSG/releases/download/v1.3.0/regen-example-1.3.0.zip) and extract `regen-example-1.3.0/`.

```sh
regen build --site regen-example-1.3.0
```

The build writes English and German pages into `regen-example-1.3.0/dist/`. [Edit the localized content](docs/guide.md#localized-yaml), rebuild, and [preview locally](docs/guide.md#preview-locally-with-caddy).

Rather skip the compiler? Use [cargo-binstall](docs/releasing.md#cargo-binstall), a [native binary](docs/releasing.md#native-binaries) or a [container](docs/releasing.md#container-image).

## Built with ReGen

ReGen already builds real sites:

- **[LedAlert Field Manual](https://alert.critx.ai/)** — Documentation for LedAlert, another CritX project for spatial desktop notifications using WLED. [Documentation source](https://github.com/CritX-ai/LedAlert/tree/main/docs).
- **[jan.toennemann.net](https://jan.toennemann.net/)** — a bilingual portfolio of values, photography, music and research.
- **[ReGen's documentation](https://regen.critx.ai/legacy/)** — built by the tool it explains. [See the source](examples/build_docs.rs).
- **[CritX Workflow Suite — Hephaestus](https://critx.ai/workflow/)** — a custom Rust [`PageParser`](docs/reference.md#additional-page-formats-rust-api) turns Markdown documentation into ReGen pages with source-linked protocol and artifact exploration. [Source repository](https://github.com/CritX-ai/critx-workflow).
- **[CritX CERT — Ares⁻¹](https://critx.ai/cert/)** — reuses the workflow suite's Markdown parser extension and shared documentation shell for its independently versioned assessment-tool documentation. [Source repository](https://github.com/CritX-ai/critx-cert).

## Architecture overview

These properties keep the build predictable:

- **Same inputs, same core output.** The stock YAML pipeline produces the same paths and bytes from the same inputs, executable and effective settings. Hook and custom-parser effects sit outside that guarantee.
- **Explicit extension points.** Tera templates own page markup; Rust callers can supply a [`PageParser`](docs/reference.md#additional-page-formats-rust-api) for additional page formats or use [`render_document`](docs/reference.md#standalone-document-rendering-rust-api) for standalone inline documents.
- **Prepare, check, then replace.** ReGen stages output beside the previous site and runs selected [regression checks](docs/reference.md#regression-checks) before installation; a preparation failure leaves the previous site in place.
- **Translations are explicit.** Matching page IDs connect languages even when their slugs differ. A missing translation stops the build instead of substituting another language.

[Explore the architecture](docs/architecture.md) · [Deploy your site](docs/deployment.md)

## Project policy

ReGen's original code and documentation use [WTFPL v2](LICENSE). Fonts, the GitHub icon, dependencies and the CritX logo retain their [separate licensing terms](docs/license.md). The CritX logo may remain only in unmodified bundled copies unless separately permitted.

**Pull requests and issues are disabled**; see the [contribution policy](CONTRIBUTING.md) and [security policy](SECURITY.md).
