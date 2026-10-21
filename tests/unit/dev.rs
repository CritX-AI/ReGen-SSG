//! Dev orchestration against real builds, files and a fake Caddy process.

use super::{DevEvent, DevOptions, caddyfile, display_root, serve_dev};
use crate::test_support::tempdir;
use std::ffi::OsStr;
use std::fs;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use tempfile::TempDir;

fn site() -> TempDir {
    let temp = tempdir();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/minimal");
    for entry in walkdir::WalkDir::new(&source)
        .into_iter()
        .map(Result::unwrap)
    {
        let relative = entry.path().strip_prefix(&source).unwrap();
        if matches!(relative.components().next(), Some(part) if part.as_os_str() == "dist") {
            continue;
        }
        let destination = temp.path().join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&destination).unwrap();
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
    temp
}

/// The fake Caddy test target that `cargo test --all-targets` built for this run.
///
/// Test executables share `deps/` under hashed names; the newest one belongs to
/// this run's feature selection because Cargo builds every target before testing.
pub(crate) fn fake_caddy() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    fs::read_dir(exe.parent().unwrap())
        .expect("list test executables")
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("fake_caddy-")
                && path.extension().unwrap_or_default() == std::env::consts::EXE_EXTENSION
        })
        .max_by_key(|path| fs::metadata(path).unwrap().modified().unwrap())
        .expect("build the fake_caddy test target with --all-targets")
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn options(caddy: Option<&OsStr>, port: u16) -> DevOptions<'_> {
    DevOptions {
        build: crate::BuildOptions::default(),
        port,
        caddy,
        poll_interval: Duration::from_millis(20),
        startup_timeout: Duration::from_secs(20),
    }
}

/// Owned event summaries: kind, generation (0 for serving) and detail.
type Event = (&'static str, u64, String);

fn run(
    root: PathBuf,
    caddy: Option<PathBuf>,
    port: u16,
) -> (
    Arc<AtomicBool>,
    Receiver<Event>,
    JoinHandle<anyhow::Result<()>>,
) {
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = channel();
    let flag = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        serve_dev(
            &root,
            &options(caddy.as_deref().map(Path::as_os_str), port),
            &flag,
            &mut |event| {
                let event = match event {
                    DevEvent::Built {
                        generation,
                        summary,
                    } => ("built", generation, summary.output.display().to_string()),
                    DevEvent::Failed { generation, error } => {
                        ("failed", generation, format!("{error:#}"))
                    }
                    DevEvent::Serving { url } => ("serving", 0, url.to_owned()),
                };
                sender.send(event).unwrap();
            },
        )
    });
    (stop, receiver, handle)
}

fn next(receiver: &Receiver<Event>) -> Event {
    receiver.recv_timeout(Duration::from_secs(60)).unwrap()
}

fn state(root: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(root.join(".regen-dev/control/state.json")).unwrap()).unwrap()
}

fn home(root: &Path) -> String {
    fs::read_to_string(root.join(".regen-dev/output/index.html")).unwrap()
}

#[test]
fn watcher_rebuilds_annotated_output_and_keeps_the_last_good_build() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    let (stop, events, handle) = run(root.clone(), None, 8123);

    let (kind, generation, output) = next(&events);
    assert_eq!((kind, generation), ("built", 1));
    assert!(output.ends_with("output"));
    assert_eq!(state(&root)["ok"], true);
    let html = home(&root);
    assert!(html.contains("data-regen-template=\"templates/page.html:3:1\""));
    assert!(html.contains(" rel=\"canonical\" href=\"http://127.0.0.1:8123/\""));
    assert!(html.contains("\"page\":\"content/en/pages/index.yaml\""));
    assert!(html.contains("\"path\":\"data.lines[0]\",\"line\":7"));
    assert!(html.contains("<script src=\"/__regen/client.js\" defer></script>"));
    assert!(
        fs::read_to_string(root.join(".regen-dev/control/client.js"))
            .unwrap()
            .contains("/__regen/state.json")
    );
    assert!(!root.join("dist").exists() && !root.join("review").exists());

    fs::write(
        &page,
        original.replace("Is quiet now,", "Is very quiet now,"),
    )
    .unwrap();
    assert_eq!(next(&events).0, "built");
    assert!(home(&root).contains("Is very quiet now,"));

    fs::write(&page, "title: [unterminated\n").unwrap();
    let (kind, generation, error) = next(&events);
    assert_eq!((kind, generation), ("failed", 3));
    assert!(error.contains("index.yaml"), "{error}");
    let failed = state(&root);
    assert_eq!(
        (failed["ok"].as_bool(), failed["generation"].as_u64()),
        (Some(false), Some(3))
    );
    assert!(failed["error"].as_str().unwrap().contains("index.yaml"));
    assert!(home(&root).contains("Is very quiet now,"));

    stop.store(true, Ordering::SeqCst);
    handle.join().unwrap().unwrap();
}

#[test]
fn caddy_serves_until_stopped_and_is_terminated() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let port = free_port();
    let (stop, events, handle) = run(root.clone(), Some(fake_caddy()), port);
    assert_eq!(next(&events).0, "built");
    let (kind, _, url) = next(&events);
    assert_eq!(
        (kind, url),
        ("serving", format!("http://127.0.0.1:{port}/"))
    );
    TcpStream::connect(("127.0.0.1", port)).unwrap();
    let config = fs::read_to_string(root.join(".regen-dev/control/Caddyfile")).unwrap();
    assert!(config.contains(&format!("http://127.0.0.1:{port} {{")));
    stop.store(true, Ordering::SeqCst);
    handle.join().unwrap().unwrap();
    // Dropping the child kills it, so the port is free again.
    TcpListener::bind(("127.0.0.1", port)).unwrap();
}

fn start_error(root: &Path, caddy: &Path, port: u16, timeout: Duration) -> String {
    let mut options = options(Some(caddy.as_os_str()), port);
    options.startup_timeout = timeout;
    let error = serve_dev(root, &options, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
    format!("{error:#}")
}

#[test]
fn caddy_start_failures_are_reported() {
    let temp = site();
    let root = temp.path();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();

    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let error = start_error(root, &fake_caddy(), port, Duration::from_secs(5));
    assert_eq!(
        error,
        format!(
            "127.0.0.1:{port} is unavailable: {}",
            error.split(": ").nth(1).unwrap()
        )
    );
    drop(held);

    let missing = root.join("no-such-caddy");
    let error = start_error(root, &missing, free_port(), Duration::from_secs(5));
    assert!(error.starts_with("cannot start Caddy ("), "{error}");

    fs::write(control.join("fake-caddy-mode"), "exit").unwrap();
    let error = start_error(root, &fake_caddy(), free_port(), Duration::from_secs(20));
    assert!(error.starts_with("Caddy exited unexpectedly"), "{error}");

    fs::write(control.join("fake-caddy-mode"), "silent").unwrap();
    let error = start_error(root, &fake_caddy(), free_port(), Duration::from_millis(300));
    assert!(error.contains("did not accept connections"), "{error}");
}

#[test]
fn invalid_site_directories_fail_before_watching() {
    let temp = tempdir();
    let error = serve_dev(
        &temp.path().join("missing"),
        &options(None, 8000),
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(error.to_string(), "site directory does not exist");
}

#[test]
fn caddyfile_disables_admin_and_binds_loopback_only() {
    let text = caddyfile(
        Path::new("/site/.regen-dev/output"),
        Path::new("/site/.regen-dev/control"),
        8123,
    )
    .unwrap();
    assert_eq!(
        text,
        "{\n\tadmin off\n\tauto_https off\n\tpersist_config off\n}\n\nhttp://127.0.0.1:8123 {\n\tbind 127.0.0.1\n\theader Cache-Control \"no-store\"\n\thandle_path /__regen/* {\n\t\troot * \"/site/.regen-dev/control\"\n\t\tfile_server\n\t}\n\thandle {\n\t\troot * \"/site/.regen-dev/output\"\n\t\tfile_server\n\t}\n}\n"
    );
    let error = caddyfile(Path::new("/a{b/output"), Path::new("/c"), 1).unwrap_err();
    assert_eq!(
        error.to_string(),
        "site path \"/a{b/output\" cannot be quoted in a Caddyfile"
    );
    let error = caddyfile(Path::new("/o"), Path::new("/a}b"), 1).unwrap_err();
    assert!(error.to_string().contains("cannot be quoted"));
}

#[test]
fn display_root_strips_windows_verbatim_prefixes_only() {
    assert_eq!(display_root(Path::new(r"\\?\D:\site")), r"D:\site");
    assert_eq!(
        display_root(Path::new(r"\\?\UNC\host\share\site")),
        r"\\host\share\site"
    );
    assert_eq!(display_root(Path::new("/srv/site")), "/srv/site");
}
