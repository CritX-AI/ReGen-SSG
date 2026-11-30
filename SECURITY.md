# Security policy

ReGen's attack surface is **the builder, its dependencies and the release pipeline**, plus the content you choose to publish.

## Runtime trust boundaries

- **Build trusted source in a private, unchanged working tree.** Templates, content and configured hook commands are author-controlled; ReGen is not a hostile-upload sandbox or a concurrent-filesystem security boundary. Pre hooks may prepare inputs, but those inputs must remain unchanged during core generation.
- **Paths and replacement are checked.** Input symlinks, special files, traversal, nonportable names and output collisions are rejected. Core preparation failures preserve the previous selected `dist/` or `review/`; cleanup or required post-hook errors can occur after new output is installed. The ownership manifest is a local marker, not authentication; interrupted replacement needs [manual recovery](docs/architecture.md#output-ownership-and-interruption-recovery). Trusted hook effects are outside this transaction.
- **Hooks require the non-default `hooks` feature and trusted configuration.** Standard binaries cannot execute hooks and reject nonempty effective hook lists. See [hook setup](docs/reference.md#trusted-build-hooks). Commands run with the build user's privileges, environment and credentials: they are not sandboxed or resource-limited and may access the network. Review inherited lists and use external isolation for untrusted projects.
- **Post-hook errors do not roll back an installed site.** Eligible hooks all run against the fixed primary build result. Changing generated files invalidates the already-written manifest; ReGen does not rehash those changes. Failure details are opt-in via `error_details`, bounded to 8192 UTF-8 bytes, and may disclose local paths or content. Inherited error-detail variables are cleared. Invalid configuration or unavailable requested features fail before any hook runs. See the [hook lifecycle](docs/architecture.md#trusted-process-boundary).
- **Generated HTML can do what its author writes.** Templates can include scripts, remote URLs and unescaped `safe` markup. HTML autoescaping does not sanitize JavaScript, CSS or URL schemes. Review what you publish.
- **Minification is not sanitization or a guarantee of equivalent behavior.** Enabling HTML accepts native whitespace and attribute normalization; enabled CSS/JS processing parses and serializes rather than copying bytes. Destructive opt-ins can discard notices or observable work. Review [minifier controls and risks](docs/reference.md#minifier-controls), understand the limits of [static regression checks](docs/reference.md#regression-checks), and compute CSP hashes from final output.
- **`regen dev` is for a trusted local machine.** It starts the configured Caddy executable with the current user's privileges, serves `.regen-dev/output` on `127.0.0.1` without authentication and embeds the absolute site path and source text in dev pages. Never deploy dev output. Dev control paths reject symlinks and nonregular entries under the same stable-tree assumption as builds. The VS Code extension needs a trusted workspace, reads executable paths only from user or machine settings and opens only existing files below `content/` or `templates/` of a site in that workspace. See the [dev server boundary](docs/architecture.md#dev-server-boundary).
- **The generation core is offline and deterministic.** With no configured hooks, generation launches no external commands and makes no network requests, including CSS import/URL fetching. The same inputs, executable and effective settings determine core output; arbitrary hook effects are outside that guarantee. Toolchain/dependency installation, release operations and visitors' browsers have separate network behavior.

## Relevant security reports

Report reproducible **unexpected file access or overwrite, unintended code execution, escaping failures in supported HTML contexts, editor-open requests escaping their site, or release/artifact-integrity bypasses**.

Authored scripts, deliberately unescaped HTML, explicitly configured trusted commands, a compromised host, and hostile concurrent source mutation are not failures of those boundaries. Resource-intensive templates and hooks need build isolation and external limits.

## Version scope and reporting

[Report a vulnerability privately on GitHub](https://github.com/CritX-AI/ReGen-SSG/security/advisories/new). Confidential reporting is enabled. Do not disclose vulnerabilities in public issues or pull requests.

Include the ReGen version, OS/architecture, what went wrong, its impact and a minimal shareable reproduction. Keep credentials, personal paths and exploit details out of public discussions.

## Exact pins

The [Rust](https://www.rust-lang.org/) toolchain is pinned to **1.99.1**. Direct crates use exact versions; `Cargo.lock` records the dependency graph and checksums. Oxc remains at 0.95.0 to match minify-html 0.18.1's unconditional dependencies; updating only ReGen's direct Oxc pins would retain that older family alongside a second version.

Pins prevent surprise upgrades, not malicious dependencies. Native archives include [third-party notices](docs/releasing.md#archive-contents-and-notices).

Download checksums detect changed bytes; they are not signatures. Native binaries are not code-signed or notarized.

[Testing](docs/testing.md) describes what is checked and what those checks leave out.

## Known transitive advisory

The locked default-feature graph includes **rkyv 0.7.46**, affected by [RUSTSEC-2026-0235](https://rustsec.org/advisories/RUSTSEC-2026-0235.html), through minify-html → lightningcss → parcel_sourcemap. The fixed rkyv 0.8.17+ is outside parcel_sourcemap 2.1.1's version requirement; minify-html 0.18.1 provides no Cargo feature to disable that transitive source-map support.

Static inspection of these exact versions found no public ReGen CLI or library path to rkyv archive validation/deserialization: ReGen supplies no CSS output source map, does not use the CSS bundler, and disables inline CSS/JS processing in the HTML minifier. CSS parsing records source-map URLs without reading archives; lightningcss has no caller of parcel_sourcemap's binary `from_buffer` archive reader. ReGen's YAML/HTML development source maps are a separate implementation.

This is a bounded source-level reachability assessment, **not a successful security audit, an advisory suppression, or a fix to the affected package**. The affected dependency remains visible. Publication requires a release-owner decision on holding for upstream remediation or explicitly accepting the bounded residual risk.
