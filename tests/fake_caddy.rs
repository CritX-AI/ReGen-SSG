//! Test double for `regen dev`; not a server and not part of the distribution.
//!
//! Built as a harness-free test target, so `cargo test` runs it once with its
//! own filter arguments, which does nothing. Invoked as `run`, it accepts the exact `run --config FILE --adapter caddyfile` invocation, reads the
//! port from the generated Caddyfile and accepts loopback connections until it is
//! killed. A `fake-caddy-mode` file beside the Caddyfile selects failure modes:
//! `exit` exits immediately with status 3; `exit-after-serving` accepts the
//! startup probe and then exits; `silent` never listens.

use std::net::TcpListener;
use std::path::Path;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_none_or(|command| command != "run") {
        return;
    }
    assert_eq!(args.len(), 5, "unexpected arguments {args:?}");
    assert_eq!((args[0].as_str(), args[1].as_str()), ("run", "--config"));
    assert!(
        args[2].ends_with("Caddyfile"),
        "unexpected config {}",
        args[2]
    );
    assert_eq!(
        (args[3].as_str(), args[4].as_str()),
        ("--adapter", "caddyfile")
    );
    let config = Path::new(&args[2]);
    let text = std::fs::read_to_string(config).expect("read the Caddyfile");
    assert!(text.contains("admin off") && text.contains("bind 127.0.0.1"));
    let port: u16 = text
        .split("http://127.0.0.1:")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|port| port.parse().ok())
        .expect("Caddyfile names a loopback port");
    let mode =
        std::fs::read_to_string(config.with_file_name("fake-caddy-mode")).unwrap_or_default();
    match mode.trim() {
        "exit" => std::process::exit(3),
        "exit-after-serving" => {
            let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind the dev port");
            let _ = listener.incoming().next();
            std::process::exit(3);
        }
        "silent" => loop {
            std::thread::sleep(Duration::from_secs(60));
        },
        _ => {
            let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind the dev port");
            for stream in listener.incoming() {
                drop(stream);
            }
        }
    }
}
