//! `regen dev`: watch site sources, rebuild annotated dev output and serve it.
//!
//! Dev output lives in the separately owned `.regen-dev/output` tree and is never
//! a release artifact. Serving is delegated to a Caddy child process bound to
//! 127.0.0.1 with its admin API disabled; reloads poll a small control state file,
//! so ReGen itself contains no HTTP server. Hooks do not run for dev builds.

use anyhow::{Context as _, Result, bail, ensure};
use serde::Serialize;
use std::ffi::OsStr;
use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};
use walkdir::WalkDir;

use crate::{BuildOptions, BuildSummary, files::reject_symlinks};

/// Directory beneath the site root holding dev output and control files.
pub(crate) const DEV_DIRECTORY: &str = ".regen-dev";
/// Transactionally replaced dev output, relative to the site root.
pub(crate) const DEV_OUTPUT: &str = ".regen-dev/output";

/// Inputs whose changes trigger a rebuild; generated trees are never watched.
const WATCHED: [&str; 5] = ["regen.toml", "content", "templates", "assets", "public"];

/// Live-reload client served at `/__regen/client.js` for every dev page.
const CLIENT: &str = r#"(() => {
  "use strict";
  const key = "regen-dev-scroll:" + location.pathname;
  try {
    const saved = sessionStorage.getItem(key);
    if (saved) {
      sessionStorage.removeItem(key);
      const [x, y] = JSON.parse(saved);
      addEventListener("load", () => scrollTo(x, y));
    }
  } catch (_) {}
  let seen = null;
  let banner = null;
  function show(message) {
    if (message === null) {
      if (banner) banner.remove();
      banner = null;
      return;
    }
    if (!banner) {
      banner = document.createElement("pre");
      banner.id = "regen-dev-error";
      banner.setAttribute("role", "alert");
      banner.style.cssText = "position:fixed;inset:auto 0 0 0;z-index:2147483647;margin:0;max-height:40vh;overflow:auto;padding:1em;background:#3b0d0d;color:#ffd7d7;font:13px/1.4 monospace;white-space:pre-wrap";
      document.body.append(banner);
    }
    banner.textContent = "ReGen build failed; showing the last good build.\n\n" + message;
  }
  async function poll() {
    try {
      const response = await fetch("/__regen/state.json", { cache: "no-store" });
      const state = await response.json();
      if (seen === null) {
        seen = state.generation;
      } else if (state.generation !== seen) {
        seen = state.generation;
        if (state.ok) {
          try { sessionStorage.setItem(key, JSON.stringify([scrollX, scrollY])); } catch (_) {}
          location.reload();
          return;
        }
      }
      show(state.ok ? null : state.error);
    } catch (_) {}
    setTimeout(poll, 400);
  }
  poll();
})();
"#;

/// Settings for [`serve_dev`].
pub struct DevOptions<'a> {
    /// Profile and minification overrides; [`BuildOptions::review`] is ignored
    /// because dev output always goes to `.regen-dev/output`.
    pub build: BuildOptions<'a>,
    /// Loopback port for Caddy and for the dev base URL.
    pub port: u16,
    /// Caddy executable; `None` watches and rebuilds without serving.
    pub caddy: Option<&'a OsStr>,
    /// Delay between source scans.
    pub poll_interval: Duration,
    /// Maximum wait for Caddy to accept connections.
    pub startup_timeout: Duration,
}

/// Progress reported by [`serve_dev`].
pub enum DevEvent<'a> {
    /// A dev build was installed; `generation` counts build attempts from 1.
    Built {
        /// Build attempt number shared with the live-reload state.
        generation: u64,
        /// Counts and destination of the installed dev output.
        summary: &'a BuildSummary,
    },
    /// A failed dev build leaves any installed output unchanged.
    Failed {
        /// Build attempt number shared with the live-reload state.
        generation: u64,
        /// Configuration, content, template or output error.
        error: &'a anyhow::Error,
    },
    /// Caddy accepts connections at `url`.
    Serving {
        /// Loopback URL of the dev site root.
        url: &'a str,
    },
}

#[derive(Serialize)]
struct State<'a> {
    format: u32,
    generation: u64,
    ok: bool,
    error: Option<&'a str>,
}

/// Watch a site, rebuild dev output on change and optionally serve it with Caddy.
///
/// The first build runs before Caddy starts. Later builds start when a watched
/// path's size or modification time changes; failures keep the last good output
/// and publish the error to the live-reload client. Returns when `stop` becomes
/// true, after terminating Caddy.
///
/// Dev pages carry source annotations, a provenance JSON block and a reload
/// script, use `http://127.0.0.1:<port>` as their base URL and must not be
/// deployed. Build hooks are not run.
///
/// # Errors
///
/// Returns an error for an invalid site directory, an unavailable port, a Caddy
/// executable that cannot start, listen or keep running, or failures writing
/// `.regen-dev/control`. Build errors are reported as [`DevEvent::Failed`].
pub fn serve_dev(
    root: &Path,
    options: &DevOptions<'_>,
    stop: &AtomicBool,
    events: &mut dyn FnMut(DevEvent<'_>),
) -> Result<()> {
    reject_symlinks(root)?;
    let root = fs::canonicalize(root).context("site directory does not exist")?;
    let control = root.join(DEV_DIRECTORY).join("control");
    // Inspect every control path before creating directories or replacing files.
    // As with normal builds, the caller must keep the tree stable during access.
    for directory in [
        control.parent().expect("control has a parent"),
        control.as_path(),
    ] {
        ensure!(
            reject_symlinks(directory)?.is_none_or(|metadata| metadata.is_dir()),
            "not a directory: {}",
            directory.display()
        );
    }
    for name in ["client.js", "state.json.partial", "state.json", "Caddyfile"] {
        check_control_file(&control.join(name))?;
    }
    fs::create_dir_all(&control).context("cannot create .regen-dev/control")?;
    fs::write(control.join("client.js"), CLIENT).context("cannot write the dev client")?;
    let url = format!("http://127.0.0.1:{}", options.port);
    let mut generation = 0;
    let mut built = fingerprint(&root);
    let initial_build = rebuild(&root, &control, options, &url, &mut generation, events)?;
    let mut server = match (initial_build, options.caddy) {
        (true, Some(program)) => {
            let caddy = Caddy::start(program, &root, &control, options)?;
            events(DevEvent::Serving {
                url: &format!("{url}/"),
            });
            Some(caddy)
        }
        _ => None,
    };
    while !stop.load(Ordering::SeqCst) {
        if let Some(caddy) = &mut server {
            caddy.check()?;
        }
        sleep(options.poll_interval);
        let current = fingerprint(&root);
        if current != built {
            built = current;
            let successful = rebuild(&root, &control, options, &url, &mut generation, events)?;
            if successful
                && server.is_none()
                && let Some(program) = options.caddy
            {
                let caddy = Caddy::start(program, &root, &control, options)?;
                events(DevEvent::Serving {
                    url: &format!("{url}/"),
                });
                server = Some(caddy);
            }
        }
    }
    Ok(())
}

fn check_control_file(path: &Path) -> Result<()> {
    ensure!(
        reject_symlinks(path)?.is_none_or(|metadata| metadata.is_file()),
        "not a regular control file: {}",
        path.display()
    );
    Ok(())
}

fn rebuild(
    root: &Path,
    control: &Path,
    options: &DevOptions<'_>,
    url: &str,
    generation: &mut u64,
    events: &mut dyn FnMut(DevEvent<'_>),
) -> Result<bool> {
    *generation += 1;
    let result = crate::build_dev(root, &options.build, url, &display_root(root));
    let error = result.as_ref().err().map(|error| format!("{error:#}"));
    let state = State {
        format: 1,
        generation: *generation,
        ok: error.is_none(),
        error: error.as_deref(),
    };
    let mut bytes = serde_json::to_vec(&state).expect("state contains only plain values");
    bytes.push(b'\n');
    // Replace atomically so Caddy never serves a partially written state.
    let partial = control.join("state.json.partial");
    let destination = control.join("state.json");
    check_control_file(&partial)?;
    check_control_file(&destination)?;
    fs::write(&partial, bytes).context("cannot write dev state")?;
    fs::rename(&partial, &destination).context("cannot replace dev state")?;
    match &result {
        Ok(summary) => events(DevEvent::Built {
            generation: *generation,
            summary,
        }),
        Err(error) => events(DevEvent::Failed {
            generation: *generation,
            error,
        }),
    }
    Ok(result.is_ok())
}

/// Sorted path, size and modification time of every watched input.
fn fingerprint(root: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    let mut entries = Vec::new();
    for name in WATCHED {
        let walk = WalkDir::new(root.join(name)).sort_by_file_name();
        for entry in walk.into_iter().flatten() {
            if let Ok(metadata) = entry.metadata() {
                entries.push((entry.into_path(), metadata.len(), metadata.modified().ok()));
            }
        }
    }
    entries
}

/// Render a canonical path for editors, without the Windows verbatim prefix.
pub(crate) fn display_root(root: &Path) -> String {
    let text = root.display().to_string();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}

/// Caddyfile serving dev output, with `/__regen/*` mapped to the control directory.
pub(crate) fn caddyfile(output: &Path, control: &Path, port: u16) -> Result<String> {
    let quote = |path: &Path| {
        let text = display_root(path).replace('\\', "/");
        ensure!(
            !text.contains(['"', '\n', '\r', '{', '}']),
            "site path {text:?} cannot be quoted in a Caddyfile"
        );
        Ok(format!("\"{text}\""))
    };
    Ok(format!(
        "{{\n\tadmin off\n\tauto_https off\n\tpersist_config off\n}}\n\nhttp://127.0.0.1:{port} {{\n\tbind 127.0.0.1\n\theader Cache-Control \"no-store\"\n\thandle_path /__regen/* {{\n\t\troot * {}\n\t\tfile_server\n\t}}\n\thandle {{\n\t\troot * {}\n\t\tfile_server\n\t}}\n}}\n",
        quote(control)?,
        quote(output)?
    ))
}

/// Caddy child process, terminated when dropped.
struct Caddy(Child);

impl Caddy {
    fn start(
        program: &OsStr,
        root: &Path,
        control: &Path,
        options: &DevOptions<'_>,
    ) -> Result<Self> {
        let port = options.port;
        drop(
            TcpListener::bind(("127.0.0.1", port))
                .with_context(|| format!("127.0.0.1:{port} is unavailable"))?,
        );
        let config = control.join("Caddyfile");
        check_control_file(&config)?;
        fs::write(&config, caddyfile(&root.join(DEV_OUTPUT), control, port)?)
            .context("cannot write the Caddyfile")?;
        let child = Command::new(program)
            .arg("run")
            .arg("--config")
            .arg(&config)
            .args(["--adapter", "caddyfile"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .with_context(|| format!("cannot start Caddy ({})", Path::new(program).display()))?;
        let mut caddy = Self(child);
        let deadline = Instant::now() + options.startup_timeout;
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            caddy.check()?;
            ensure!(
                Instant::now() < deadline,
                "Caddy did not accept connections on 127.0.0.1:{port} within {:?}",
                options.startup_timeout
            );
            sleep(Duration::from_millis(50));
        }
        Ok(caddy)
    }

    fn check(&mut self) -> Result<()> {
        if let Some(status) = self.0.try_wait().context("cannot query Caddy")? {
            bail!("Caddy exited unexpectedly ({status})");
        }
        Ok(())
    }
}

impl Drop for Caddy {
    fn drop(&mut self) {
        // Already-exited children report an error here; nothing remains to stop.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
#[path = "../tests/unit/dev.rs"]
mod tests;
