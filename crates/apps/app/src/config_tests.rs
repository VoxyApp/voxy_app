//! Startup parser and native filesystem tests, run by the app test suite.
#![cfg(not(target_arch = "wasm32"))]

use super::{StartupConfig, StartupError, StartupMode};
use std::{
    ffi::OsString,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "voxy-startup-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn config(&self, flags: &[&str]) -> StartupConfig {
        let mut args = vec![OsString::from("--data-dir"), self.0.as_os_str().to_owned()];
        args.extend(flags.iter().map(OsString::from));
        StartupConfig::from_args(args).unwrap()
    }
    fn seed(&self) {
        for name in [
            "client.sqlite",
            "client.sqlite-wal",
            "client.sqlite-shm",
            "server.sqlite",
            "server.sqlite-wal",
            "server.sqlite-shm",
            "unrelated.db",
        ] {
            fs::write(self.0.join(name), name).unwrap();
        }
        fs::create_dir(self.0.join("keep")).unwrap();
        fs::write(self.0.join("keep/nested.db"), "nested").unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // Only this test's newly created, unique temporary directory is removed.
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "alloc-profiling")]
#[test]
fn demo_screens_is_accepted_without_changing_startup_policy() {
    let config = StartupConfig::from_args(["--demo-screens"]).unwrap();
    assert_eq!(config.mode(), &StartupMode::Recover);
    assert_eq!(config.data_dir(), std::path::Path::new("./runtime/voxy"));
    for args in [
        ["--demo-screens", "--reset-client", "--data-dir=custom"],
        ["--reset-client", "--data-dir=custom", "--demo-screens"],
    ] {
        let config = StartupConfig::from_args(args).unwrap();
        assert_eq!(config.mode(), &StartupMode::ResetClient);
        assert_eq!(config.data_dir(), std::path::Path::new("custom"));
    }
}

#[cfg(not(feature = "alloc-profiling"))]
#[test]
fn demo_screens_is_rejected_without_alloc_profiling() {
    assert!(matches!(
        StartupConfig::from_args(["--demo-screens"]),
        Err(StartupError::UnknownArgument(arg)) if arg == "--demo-screens"
    ));
}

#[test]
fn default_recovery_preserves_both_databases_and_sidecars() {
    let fixture = Fixture::new();
    fixture.seed();
    let config = fixture.config(&[]);
    assert_eq!(config.mode(), &StartupMode::Recover);
    let paths = config.prepare_native_paths().unwrap();
    assert_eq!(paths.client_db(), fixture.0.join("client.sqlite"));
    assert_eq!(paths.server_db(), fixture.0.join("server.sqlite"));
    for name in [
        "client.sqlite",
        "client.sqlite-wal",
        "client.sqlite-shm",
        "server.sqlite",
        "server.sqlite-wal",
        "server.sqlite-shm",
    ] {
        assert_eq!(fs::read_to_string(fixture.0.join(name)).unwrap(), name);
    }
}

#[test]
fn reset_client_preserves_server_and_unrelated_files() {
    check_reset(&["--reset-client"], false);
}

#[test]
fn reset_server_resets_both_regardless_of_flag_order() {
    check_reset(&["--reset-server", "--reset-client"], true);
    check_reset(&["--reset-client", "--reset-server"], true);
}

fn check_reset(flags: &[&str], server_reset: bool) {
    let fixture = Fixture::new();
    fixture.seed();
    let config = fixture.config(flags);
    config.prepare_native_paths().unwrap();
    config.prepare_native_paths().unwrap(); // Missing owned files are harmless.
    for suffix in ["", "-wal", "-shm"] {
        assert!(!fixture.0.join(format!("client.sqlite{suffix}")).exists());
        let server = format!("server.sqlite{suffix}");
        if server_reset {
            assert!(!fixture.0.join(server).exists());
        } else {
            assert_eq!(fs::read_to_string(fixture.0.join(&server)).unwrap(), server);
        }
    }
    assert_eq!(
        fs::read_to_string(fixture.0.join("unrelated.db")).unwrap(),
        "unrelated.db"
    );
    assert_eq!(
        fs::read_to_string(fixture.0.join("keep/nested.db")).unwrap(),
        "nested"
    );
}

#[test]
fn creates_missing_data_dir_without_opening_databases() {
    let fixture = Fixture::new();
    let nested = fixture.0.join("new/data with spaces");
    let config =
        StartupConfig::from_args([OsString::from("--data-dir"), nested.into_os_string()]).unwrap();
    let paths = config.prepare_native_paths().unwrap();
    assert!(config.data_dir().is_dir());
    assert!(!paths.client_db().exists());
    assert!(!paths.server_db().exists());
}

#[test]
fn rejects_unexpected_directory_before_deleting_anything() {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("client.sqlite"), "preserve").unwrap();
    fs::create_dir(fixture.0.join("server.sqlite-shm")).unwrap();
    let error = fixture
        .config(&["--reset-server"])
        .prepare_native_paths()
        .unwrap_err();
    assert!(matches!(error, StartupError::NotRegularFile(_)));
    assert_eq!(
        fs::read_to_string(fixture.0.join("client.sqlite")).unwrap(),
        "preserve"
    );
}

#[test]
fn invalid_arguments_are_typed_errors() {
    for args in [
        vec!["--data-dir"],
        vec!["--data-dir="],
        vec!["--data-dir", "--reset-server"],
    ] {
        assert!(matches!(
            StartupConfig::from_args(args),
            Err(StartupError::MissingDataDir)
        ));
    }
    assert!(matches!(
        StartupConfig::from_args(["--data-dir=a", "--data-dir=b"]),
        Err(StartupError::DuplicateDataDir)
    ));
    assert!(matches!(
        StartupConfig::from_args(["--typo"]),
        Err(StartupError::UnknownArgument(_))
    ));
    assert_eq!(
        StartupConfig::from_args(["--data-dir=a b"])
            .unwrap()
            .data_dir(),
        std::path::Path::new("a b")
    );
    let default = StartupConfig::from_args(std::iter::empty::<OsString>()).unwrap();
    assert_eq!(default.data_dir(), std::path::Path::new("./runtime/voxy"));
    assert_eq!(default.mode(), &StartupMode::Recover);
}

#[test]
fn file_as_data_dir_returns_io_error() {
    let fixture = Fixture::new();
    fs::write(fixture.0.join("file"), "keep").unwrap();
    let config = StartupConfig::from_args([
        OsString::from("--data-dir"),
        fixture.0.join("file").into_os_string(),
    ])
    .unwrap();
    let error = config.prepare_native_paths().unwrap_err();
    assert!(matches!(error, StartupError::Io { .. }));
    assert!(std::error::Error::source(&error).is_some());
    assert!(error.to_string().contains("startup path"));
}
