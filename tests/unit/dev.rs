//! Dev orchestration against real builds, files and a fake Caddy process.

use super::{DevEvent, DevOptions, caddyfile, display_root, serve_dev};
use crate::test_support::tempdir;
use std::ffi::OsStr;
use std::fs;
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use tempfile::TempDir;

fn site() -> TempDir {
    copy_minimal(tempdir())
}

/// A site below `/tmp`: Unix socket paths are limited to about 104 bytes, which
/// control paths below macOS's per-user temporary directory exceed.
#[cfg(unix)]
fn short_site() -> TempDir {
    let parent = fs::canonicalize("/tmp").expect("canonicalize /tmp");
    copy_minimal(tempfile::tempdir_in(parent).expect("create a short fixture directory"))
}

/// Replace a watched input with one rename. The dev server polls while a test
/// edits sources, and could otherwise read an in-place write half finished.
fn replace(root: &Path, path: &Path, contents: impl AsRef<[u8]>) {
    let staged = root.join(".regen-test-replacement");
    fs::write(&staged, contents).unwrap();
    fs::rename(&staged, path).unwrap();
}

fn copy_minimal(temp: TempDir) -> TempDir {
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

/// A loopback port that no other test in this process has received. Windows can
/// hand a just-released port out again; a test probing its own port would then
/// reach another test's single-connection fake Caddy.
fn free_port() -> u16 {
    static ISSUED: std::sync::Mutex<std::collections::BTreeSet<u16>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    loop {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        if ISSUED.lock().unwrap().insert(port) {
            return port;
        }
    }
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

/// The next event after further failures of the still-broken page. The first poll
/// may detect the write made just before the dev server started (Windows directory
/// metadata can lag) and rebuild the same failure; the repair must still build.
fn next_after_page_failures(receiver: &Receiver<Event>) -> Event {
    loop {
        let event = next(receiver);
        if event.0 != "failed" {
            return event;
        }
        assert!(event.2.contains("index.yaml"), "{}", event.2);
    }
}

fn state(root: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(root.join(".regen-dev/control/state.json")).unwrap()).unwrap()
}

fn home(root: &Path) -> String {
    fs::read_to_string(root.join(".regen-dev/output/index.html")).unwrap()
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(mode);
    fs::set_permissions(path, permissions).unwrap();
}

#[cfg(unix)]
struct PermissionGuard {
    path: PathBuf,
    mode: u32,
}

#[cfg(unix)]
impl Drop for PermissionGuard {
    fn drop(&mut self) {
        if self.path.exists() {
            set_mode(&self.path, self.mode);
        }
    }
}

#[cfg(unix)]
fn without_write(path: &Path) -> PermissionGuard {
    let mode = fs::metadata(path).unwrap().permissions().mode();
    set_mode(path, mode & !0o222);
    PermissionGuard {
        path: path.to_owned(),
        mode,
    }
}

#[test]
fn watcher_rebuilds_annotated_output_and_keeps_the_last_good_build() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    crate::build(&root).unwrap();
    let release = fs::read(root.join("dist/index.html")).unwrap();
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
    assert_eq!(fs::read(root.join("dist/index.html")).unwrap(), release);

    replace(
        temp.path(),
        &page,
        original.replace("Is quiet now,", "Is very quiet now,"),
    );
    assert_eq!(next(&events).0, "built");
    assert!(home(&root).contains("Is very quiet now,"));

    replace(temp.path(), &page, "title: [unterminated\n");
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
fn initial_failure_defers_caddy_until_a_successful_rebuild() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    fs::write(&page, "title: [unterminated\n").unwrap();
    let caddy = fake_caddy();
    let port = free_port();
    let stop = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = channel();
    let flag = Arc::clone(&stop);
    let handle = std::thread::spawn(move || {
        let options = options(Some(caddy.as_os_str()), port);
        serve_dev(&root, &options, &flag, &mut |event| {
            let event = match event {
                DevEvent::Built { generation, .. } => ("built", generation, String::new()),
                DevEvent::Failed { generation, error } => {
                    ("failed", generation, format!("{error:#}"))
                }
                DevEvent::Serving { url } => ("serving", 0, url.to_owned()),
            };
            sender.send(event).unwrap();
        })
    });

    let (kind, generation, error) = next(&receiver);
    assert_eq!((kind, generation), ("failed", 1));
    assert!(error.contains("index.yaml"), "{error}");
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());

    replace(temp.path(), &page, original);
    assert_eq!(next_after_page_failures(&receiver).0, "built");
    let (kind, _, url) = next(&receiver);
    assert_eq!(
        (kind, url),
        ("serving", format!("http://127.0.0.1:{port}/"))
    );
    TcpStream::connect(("127.0.0.1", port)).unwrap();

    stop.store(true, Ordering::SeqCst);
    handle.join().unwrap().unwrap();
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
fn caddy_exiting_after_serving_is_reported() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();
    fs::write(control.join("fake-caddy-mode"), "exit-after-serving").unwrap();
    let port = free_port();
    let (_stop, events, handle) = run(root, Some(fake_caddy()), port);

    assert_eq!(next(&events).0, "built");
    let (kind, _, url) = next(&events);
    assert_eq!(
        (kind, url),
        ("serving", format!("http://127.0.0.1:{port}/"))
    );
    let error = handle.join().unwrap().unwrap_err();
    assert!(
        error.to_string().contains("Caddy exited unexpectedly"),
        "{error}"
    );
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[test]
fn deferred_caddy_start_failures_are_reported() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    fs::write(&page, "title: [unterminated\n").unwrap();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();
    fs::write(control.join("fake-caddy-mode"), "exit").unwrap();
    let port = free_port();
    let (stop, events, handle) = run(root.clone(), Some(fake_caddy()), port);

    let (kind, generation, error) = next(&events);
    assert_eq!((kind, generation), ("failed", 1));
    assert!(error.contains("index.yaml"), "{error}");
    replace(temp.path(), &page, original);
    assert_eq!(next_after_page_failures(&events).0, "built");
    let error = handle.join().unwrap().unwrap_err();
    assert!(
        error.to_string().contains("Caddy exited unexpectedly"),
        "{error}"
    );
    assert_eq!(state(&root)["ok"], true);
    stop.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
#[test]
fn symlinked_site_roots_are_rejected_before_control_creation() {
    use std::os::unix::fs::symlink;

    let temp = site();
    let alias = temp.path().join("site-link");
    symlink(temp.path(), &alias).unwrap();
    let error = serve_dev(
        &alias,
        &options(None, 8123),
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("symlink not permitted"),
        "{error}"
    );
    assert!(!temp.path().join(".regen-dev").exists());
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

#[cfg(unix)]
#[test]
fn denied_control_directory_creation_is_reported() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let regen = root.join(".regen-dev");
    fs::create_dir(&regen).unwrap();
    let permissions = without_write(&regen);
    let denied = fs::File::create(regen.join("permission-probe")).is_err();
    if !denied {
        fs::remove_file(regen.join("permission-probe")).unwrap();
        drop(permissions);
        return;
    }
    let error = serve_dev(
        &root,
        &options(None, 8123),
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap_err();
    drop(permissions);
    assert!(
        error
            .to_string()
            .contains("cannot create .regen-dev/control"),
        "{error}"
    );
    assert!(!regen.join("control").exists());
}

#[cfg(unix)]
#[test]
fn denied_dev_client_write_is_reported() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();
    let permissions = without_write(&control);
    let denied = fs::File::create(control.join("permission-probe")).is_err();
    if !denied {
        fs::remove_file(control.join("permission-probe")).unwrap();
        drop(permissions);
        return;
    }
    let error = serve_dev(
        &root,
        &options(None, 8123),
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap_err();
    drop(permissions);
    assert!(
        error.to_string().contains("cannot write the dev client"),
        "{error}"
    );
    assert!(!control.join("client.js").exists());
}

#[cfg(unix)]
#[test]
fn denied_initial_state_write_is_reported_without_installing_state() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();
    let partial = control.join("state.json.partial");
    fs::write(&partial, b"previous partial bytes").unwrap();
    let permissions = without_write(&partial);
    let denied = fs::OpenOptions::new().write(true).open(&partial).is_err();
    if !denied {
        drop(permissions);
        return;
    }
    let error = serve_dev(
        &root,
        &options(None, 8123),
        &AtomicBool::new(true),
        &mut |_| {},
    )
    .unwrap_err();
    drop(permissions);
    assert!(
        error.to_string().contains("cannot write dev state"),
        "{error}"
    );
    assert_eq!(fs::read(&partial).unwrap(), b"previous partial bytes");
    assert!(!control.join("state.json").exists());
}

#[cfg(unix)]
#[test]
fn later_state_write_failure_preserves_previous_state() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    let (stop, events, handle) = run(root.clone(), None, free_port());
    assert_eq!(next(&events).0, "built");
    let state_path = root.join(".regen-dev/control/state.json");
    let previous_state = fs::read(&state_path).unwrap();
    let previous_home = home(&root);

    let partial = root.join(".regen-dev/control/state.json.partial");
    fs::write(&partial, b"previous partial bytes").unwrap();
    let permissions = without_write(&partial);
    let denied = fs::OpenOptions::new().write(true).open(&partial).is_err();
    if !denied {
        drop(permissions);
        stop.store(true, Ordering::SeqCst);
        handle.join().unwrap().unwrap();
        return;
    }
    replace(
        temp.path(),
        &page,
        original.replace("Is quiet now,", "Is changed now,"),
    );
    let error = handle.join().unwrap().unwrap_err();
    drop(permissions);

    assert!(
        error.to_string().contains("cannot write dev state"),
        "{error}"
    );
    assert_eq!(fs::read(&state_path).unwrap(), previous_state);
    assert_eq!(fs::read(&partial).unwrap(), b"previous partial bytes");
    assert_ne!(home(&root), previous_home);
}

#[cfg(unix)]
#[test]
fn later_state_rename_failure_preserves_previous_state() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    let (stop, events, handle) = run(root.clone(), None, free_port());
    assert_eq!(next(&events).0, "built");
    let control = root.join(".regen-dev/control");
    let state_path = control.join("state.json");
    let previous_state = fs::read(&state_path).unwrap();
    let previous_home = home(&root);
    let partial = control.join("state.json.partial");
    fs::write(&partial, b"previous partial bytes").unwrap();
    set_mode(&partial, 0o600);
    let permissions = without_write(&control);
    let probe = control.join("permission-probe");
    let denied = fs::File::create(&probe).is_err();
    if !denied {
        fs::remove_file(probe).unwrap();
        drop(permissions);
        stop.store(true, Ordering::SeqCst);
        handle.join().unwrap().unwrap();
        return;
    }

    replace(
        temp.path(),
        &page,
        original.replace("Is quiet now,", "Is changed now,"),
    );
    let error = handle.join().unwrap().unwrap_err();
    drop(permissions);

    assert!(
        error.to_string().contains("cannot replace dev state"),
        "{error}"
    );
    assert_eq!(fs::read(&state_path).unwrap(), previous_state);
    let partial_state: serde_json::Value =
        serde_json::from_slice(&fs::read(&partial).unwrap()).unwrap();
    assert_eq!(partial_state["generation"], 2);
    assert_ne!(home(&root), previous_home);
}

#[cfg(unix)]
#[test]
fn later_rebuild_rejects_nonregular_partial_state() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    let (_stop, events, handle) = run(root.clone(), None, free_port());
    assert_eq!(next(&events).0, "built");
    let state_path = root.join(".regen-dev/control/state.json");
    let previous_state = fs::read(&state_path).unwrap();
    let partial = root.join(".regen-dev/control/state.json.partial");
    fs::create_dir(&partial).unwrap();

    replace(
        temp.path(),
        &page,
        original.replace("Is quiet now,", "Is changed now,"),
    );
    let error = handle.join().unwrap().unwrap_err();

    assert!(
        error.to_string().contains("not a regular control file"),
        "{error}"
    );
    assert_eq!(fs::read(&state_path).unwrap(), previous_state);
    assert!(partial.is_dir());
}

#[cfg(unix)]
#[test]
fn later_rebuild_rejects_nonregular_destination_state() {
    use std::os::unix::fs::symlink;

    let temp = site();
    let outside = tempdir();
    let root = fs::canonicalize(temp.path()).unwrap();
    let page = root.join("content/en/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    let (_stop, events, handle) = run(root.clone(), None, free_port());
    assert_eq!(next(&events).0, "built");
    let control = root.join(".regen-dev/control");
    let destination = control.join("state.json");
    let sentinel = outside.path().join("state.json");
    let previous_state = fs::read(&destination).unwrap();
    fs::remove_file(&destination).unwrap();
    fs::write(&sentinel, &previous_state).unwrap();
    symlink(&sentinel, &destination).unwrap();

    replace(
        temp.path(),
        &page,
        original.replace("Is quiet now,", "Is changed now,"),
    );
    handle.join().unwrap().unwrap_err();

    assert_eq!(fs::read(&sentinel).unwrap(), previous_state);
    assert_eq!(fs::read_link(&destination).unwrap(), sentinel);
}

#[cfg(unix)]
#[test]
fn denied_caddyfile_write_is_reported_without_replacing_configuration() {
    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();
    let config = control.join("Caddyfile");
    fs::write(&config, b"previous Caddyfile").unwrap();
    let permissions = without_write(&config);
    let denied = fs::OpenOptions::new().write(true).open(&config).is_err();
    if !denied {
        drop(permissions);
        return;
    }
    let error = serve_dev(
        &root,
        &options(Some(fake_caddy().as_os_str()), free_port()),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap_err();
    drop(permissions);
    assert!(
        error.to_string().contains("cannot write the Caddyfile"),
        "{error}"
    );
    assert_eq!(fs::read(&config).unwrap(), b"previous Caddyfile");
    assert_eq!(state(&root)["ok"], true);
}

#[cfg(unix)]
#[test]
fn caddy_start_rejects_nonregular_configuration_before_writing() {
    use super::Caddy;

    let temp = site();
    let root = fs::canonicalize(temp.path()).unwrap();
    let control = root.join(".regen-dev/control");
    fs::create_dir_all(&control).unwrap();
    let config = control.join("Caddyfile");
    fs::create_dir(&config).unwrap();
    let caddy = fake_caddy();
    let options = options(Some(caddy.as_os_str()), free_port());
    let error = match Caddy::start(caddy.as_os_str(), &root, &control, &options) {
        Ok(_) => panic!("accepted a directory as the Caddyfile"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("not a regular control file"),
        "{error}"
    );
}

#[test]
fn invalid_caddy_configuration_path_is_reported() {
    let temp = site();
    let root = temp.path().join("site{");
    fs::create_dir(&root).unwrap();
    for entry in fs::read_dir(temp.path()).unwrap() {
        let entry = entry.unwrap();
        let source = entry.path();
        if source == root {
            continue;
        }
        fs::rename(&source, root.join(entry.file_name())).unwrap();
    }
    let mut built = 0;
    let error = serve_dev(
        &root,
        &options(Some(fake_caddy().as_os_str()), free_port()),
        &AtomicBool::new(false),
        &mut |event| {
            if matches!(event, DevEvent::Built { .. }) {
                built += 1;
            }
        },
    )
    .unwrap_err();
    assert_eq!(built, 1);
    assert!(error.to_string().contains("cannot be quoted"), "{error}");
    assert!(!root.join(".regen-dev/control/Caddyfile").exists());
}

#[test]
fn caddyfile_rejects_paths_that_break_configuration() {
    let error = caddyfile(Path::new("/a{b/output"), Path::new("/c"), 1).unwrap_err();
    assert!(error.to_string().contains("cannot be quoted"));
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

#[cfg(unix)]
#[test]
fn unsafe_control_paths_fail_before_mutating_the_site_or_external_tree() {
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    fn snapshot(root: &Path) -> Vec<(PathBuf, bool, Vec<u8>)> {
        walkdir::WalkDir::new(root)
            .sort_by_file_name()
            .into_iter()
            .map(|entry| {
                let entry = entry.unwrap();
                let directory = entry.file_type().is_dir();
                let bytes = if directory {
                    Vec::new()
                } else {
                    fs::read(entry.path()).unwrap()
                };
                (
                    entry.path().strip_prefix(root).unwrap().to_owned(),
                    directory,
                    bytes,
                )
            })
            .collect()
    }

    for relative in [
        ".regen-dev",
        ".regen-dev/control",
        ".regen-dev/control/client.js",
        ".regen-dev/control/state.json.partial",
        ".regen-dev/control/state.json",
        ".regen-dev/control/Caddyfile",
    ] {
        for kind in ["symlink", "wrong_type", "socket"] {
            let temp = if kind == "socket" {
                short_site()
            } else {
                site()
            };
            let outside = tempdir();
            let sentinel = outside.path().join("sentinel.txt");
            fs::write(&sentinel, b"outside bytes must not change").unwrap();
            let before = snapshot(outside.path());
            let path = temp.path().join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let directory = matches!(relative, ".regen-dev" | ".regen-dev/control");
            let target = if directory {
                outside.path()
            } else {
                sentinel.as_path()
            };
            let socket = match kind {
                "symlink" => {
                    symlink(target, &path).unwrap();
                    None
                }
                "socket" => Some(UnixListener::bind(&path).unwrap()),
                _ => {
                    if directory {
                        fs::write(&path, b"not a control directory").unwrap();
                    } else {
                        fs::create_dir(&path).unwrap();
                    }
                    None
                }
            };
            let original_type = fs::symlink_metadata(&path).unwrap().file_type();
            let mut events = 0;
            let result = serve_dev(
                temp.path(),
                &options(None, 8123),
                &AtomicBool::new(true),
                &mut |_| events += 1,
            );
            assert!(result.is_err(), "accepted {relative} ({kind})");
            assert_eq!(events, 0, "built before rejecting {relative} ({kind})");
            assert_eq!(
                fs::symlink_metadata(&path).unwrap().file_type(),
                original_type
            );
            if kind == "symlink" {
                assert_eq!(fs::read_link(&path).unwrap(), target);
            } else if directory && kind == "wrong_type" {
                assert_eq!(fs::read(&path).unwrap(), b"not a control directory");
            }
            assert_eq!(snapshot(outside.path()), before, "{relative} ({kind})");
            assert!(!temp.path().join(".regen-dev/output").exists());
            drop(socket);
        }
    }
}
