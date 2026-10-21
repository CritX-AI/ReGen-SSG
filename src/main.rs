//! CLI boundary for the library's build pipeline.
//!
//! Argument parsing and human-facing success/error reporting belong here; site
//! validation and output recovery remain shared with library callers.

use clap::{Parser, Subcommand};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "regen",
    version,
    about = "Reproducible multilingual static sites from Tera and YAML"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a site using an inherited profile and recoverable output replacement.
    Build {
        /// Directory containing regen.toml, templates/ and content/.
        #[arg(long, default_value = ".")]
        site: PathBuf,
        /// Build profile; overrides build.profile in regen.toml.
        #[arg(long)]
        profile: Option<String>,
        /// Write review/ using the selected profile (use --profile release for final review).
        #[arg(long)]
        review: bool,
        /// Override rendered HTML minification (off by default).
        #[arg(long, action = clap::ArgAction::Set, value_name = "BOOL")]
        minify_html: Option<bool>,
        /// Override CSS compact printing (enabled for release when compiled).
        #[arg(long, action = clap::ArgAction::Set, value_name = "BOOL")]
        minify_css: Option<bool>,
        /// Override JavaScript minification (off by default).
        #[arg(long, action = clap::ArgAction::Set, value_name = "BOOL")]
        minify_js: Option<bool>,
        /// Override the asset minifier gate; does not enable CSS/JS minification.
        #[arg(long, action = clap::ArgAction::Set, value_name = "BOOL")]
        minify_assets: Option<bool>,
        /// Check minification: true rejects differences, warn reports them, false skips checks.
        #[arg(long, value_name = "true|false|warn")]
        regression_checks: Option<regen::RegressionCheckMode>,
    },
    /// Watch a site, rebuild annotated dev output and serve it with Caddy for live editing.
    Dev {
        /// Directory containing regen.toml, templates/ and content/.
        #[arg(long, default_value = ".")]
        site: PathBuf,
        /// Build profile for dev output.
        #[arg(long, default_value = "dev")]
        profile: String,
        /// Loopback port for Caddy and the dev base URL.
        #[arg(long, default_value_t = 8000)]
        port: u16,
        /// Caddy executable.
        #[arg(long, default_value = "caddy", value_name = "PROGRAM")]
        caddy: OsString,
        /// Watch and rebuild without starting Caddy.
        #[arg(long)]
        no_serve: bool,
        /// Stop cleanly when stdin closes or reads a "quit" line (for editor integrations).
        #[arg(long)]
        control_stdin: bool,
        /// Print one JSON object per event instead of human-readable lines.
        #[arg(long)]
        json: bool,
    },
}

fn main() {
    let result = match Cli::parse().command {
        Command::Build {
            site,
            profile,
            review,
            minify_html,
            minify_css,
            minify_js,
            minify_assets,
            regression_checks,
        } => build(
            site,
            &regen::BuildOptions {
                profile: profile.as_deref(),
                review,
                minify_html,
                minify_css,
                minify_js,
                minify_assets,
                regression_checks,
            },
        ),
        Command::Dev {
            site,
            profile,
            port,
            caddy,
            no_serve,
            control_stdin,
            json,
        } => dev(
            site,
            &regen::DevOptions {
                build: regen::BuildOptions {
                    profile: Some(&profile),
                    ..regen::BuildOptions::default()
                },
                port,
                caddy: (!no_serve).then_some(caddy.as_os_str()),
                poll_interval: Duration::from_millis(250),
                startup_timeout: Duration::from_secs(15),
            },
            control_stdin,
            json,
        ),
    };
    if let Err(error) = result {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

fn build(site: PathBuf, options: &regen::BuildOptions<'_>) -> anyhow::Result<()> {
    let summary = regen::build_with_options(&site, options)?;
    println!(
        "Built {} pages in {} languages and {} assets into {}",
        summary.pages,
        summary.languages,
        summary.assets,
        summary.output.display()
    );
    Ok(())
}

/// Report dev events on stdout; `--control-stdin` lets a parent request shutdown.
fn dev(
    site: PathBuf,
    options: &regen::DevOptions<'_>,
    control_stdin: bool,
    json: bool,
) -> anyhow::Result<()> {
    let stop = Arc::new(AtomicBool::new(false));
    if control_stdin {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            for line in std::io::stdin().lines() {
                if line.map_or(true, |line| line.trim() == "quit") {
                    break;
                }
            }
            stop.store(true, Ordering::SeqCst);
        });
    }
    regen::serve_dev(&site, options, &stop, &mut |event| {
        let (message, value) = match event {
            regen::DevEvent::Built {
                generation,
                summary,
            } => (
                format!(
                    "Build {generation}: {} pages in {} languages into {}",
                    summary.pages,
                    summary.languages,
                    summary.output.display()
                ),
                serde_json::json!({"event": "built", "generation": generation, "pages": summary.pages}),
            ),
            regen::DevEvent::Failed { generation, error } => (
                format!("Build {generation} failed; keeping the last good output: {error:#}"),
                serde_json::json!({"event": "failed", "generation": generation, "error": format!("{error:#}")}),
            ),
            regen::DevEvent::Serving { url } => (
                format!("Serving {url}"),
                serde_json::json!({"event": "serving", "url": url}),
            ),
        };
        if json {
            println!("{value}");
        } else {
            println!("{message}");
        }
    })
}
