//! Service environment configuration and opt-in native startup preparation.

use grapple_utils::envs::{Result as EnvResult, get};
use std::sync::OnceLock;
use std::{
    ffi::OsString,
    fmt,
    path::{Path, PathBuf},
};

pub fn service_config() -> &'static ServiceConfig {
    static INSTANCE: OnceLock<ServiceConfig> = OnceLock::new();

    INSTANCE.get_or_init(|| {
        ServiceConfig::load_from_env()
            .unwrap_or_else(|ex| panic!("FATAL - WHOLE LOADING CONF - Cause: {ex:?}"))
    })
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;

/// Recovery preserves existing data; a server reset also invalidates client data.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum StartupMode {
    #[default]
    Recover,
    ResetClient,
    ResetServer,
}

/// Parsed startup policy. Parsing never touches the filesystem.
#[derive(Debug)]
pub struct StartupConfig {
    mode: StartupMode,
    data_dir: PathBuf,
}

impl Default for StartupConfig {
    fn default() -> Self {
        Self {
            mode: StartupMode::Recover,
            data_dir: PathBuf::from("./runtime/voxy"),
        }
    }
}

impl StartupConfig {
    /// Parses arguments **excluding** the executable name (use `args_os().skip(1)`).
    /// Both reset flags may be supplied; server reset takes precedence.
    /// Accepts `--data-dir PATH` (including native non-UTF-8 paths) and
    /// UTF-8 `--data-dir=PATH`. With `alloc-profiling`, also accepts
    /// `--demo-screens`; the UI remains responsible for reading that flag.
    pub fn from_args<I, S>(args: I) -> Result<Self, StartupError>
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        let mut config = Self::default();
        let mut args = args.into_iter().map(Into::into);
        let mut has_data_dir = false;
        while let Some(arg) = args.next() {
            #[cfg(feature = "alloc-profiling")]
            if arg == "--demo-screens" {
                continue;
            }
            if arg == "--reset-client" {
                if config.mode != StartupMode::ResetServer {
                    config.mode = StartupMode::ResetClient;
                }
            } else if arg == "--reset-server" {
                config.mode = StartupMode::ResetServer;
            } else {
                let value = if arg == "--data-dir" {
                    args.next().ok_or(StartupError::MissingDataDir)?
                } else if let Some(value) =
                    arg.to_str().and_then(|arg| arg.strip_prefix("--data-dir="))
                {
                    OsString::from(value)
                } else {
                    return Err(StartupError::UnknownArgument(arg));
                };
                if has_data_dir {
                    return Err(StartupError::DuplicateDataDir);
                }
                if value.is_empty() || value.as_encoded_bytes().starts_with(b"--") {
                    return Err(StartupError::MissingDataDir);
                }
                config.data_dir = PathBuf::from(value);
                has_data_dir = true;
            }
        }
        Ok(config)
    }

    pub fn mode(&self) -> &StartupMode {
        &self.mode
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Creates the directory and applies the selected reset before databases open.
    ///
    /// The caller must ensure **no process or task has either database open**.
    /// WAL/SHM removal is unsafe with live SQLite handles. This is not a lock or
    /// an atomic transaction: an I/O failure may leave a partially completed reset.
    /// Only six fixed owned filenames are considered; no directory is deleted.
    /// Use a trusted directory not concurrently modified by another process.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_native_paths(&self) -> Result<StartupPaths, StartupError> {
        std::fs::create_dir_all(&self.data_dir).map_err(|source| StartupError::Io {
            path: self.data_dir.to_path_buf(),
            source,
        })?;
        let paths = StartupPaths {
            client: self.data_dir.join("client.sqlite"),
            server: self.data_dir.join("server.sqlite"),
        };
        let names: &[&str] = match self.mode {
            StartupMode::Recover => &[],
            StartupMode::ResetClient => {
                &["client.sqlite", "client.sqlite-wal", "client.sqlite-shm"]
            }
            StartupMode::ResetServer => &[
                "client.sqlite",
                "client.sqlite-wal",
                "client.sqlite-shm",
                "server.sqlite",
                "server.sqlite-wal",
                "server.sqlite-shm",
            ],
        };
        // Preflight all entries before deleting any: reject directories and links
        // rather than following an unexpected entry outside our owned file set.
        for name in names {
            let path = self.data_dir.join(name);
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) if !metadata.file_type().is_file() => {
                    return Err(StartupError::NotRegularFile(path));
                }
                Ok(_) => {}
                Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(StartupError::Io { path, source }),
            }
        }
        for name in names {
            let path = self.data_dir.join(name);
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(StartupError::Io { path, source }),
            }
        }
        Ok(paths)
    }
}

/// Owned paths ready for the parent to pass to the two database open operations.
#[derive(Debug)]
pub struct StartupPaths {
    client: PathBuf,
    server: PathBuf,
}

impl StartupPaths {
    pub fn client_db(&self) -> &Path {
        &self.client
    }

    pub fn server_db(&self) -> &Path {
        &self.server
    }
}

#[derive(Debug)]
pub enum StartupError {
    UnknownArgument(OsString),
    MissingDataDir,
    DuplicateDataDir,
    NotRegularFile(PathBuf),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArgument(arg) => write!(f, "unknown startup argument: {arg:?}"),
            Self::MissingDataDir => write!(f, "--data-dir requires a nonempty path"),
            Self::DuplicateDataDir => write!(f, "--data-dir may only be specified once"),
            Self::NotRegularFile(path) => {
                write!(f, "refusing to reset non-regular file: {}", path.display())
            }
            Self::Io { path, source } => write!(f, "startup path {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for StartupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[allow(non_snake_case)]
#[derive(Debug)]
pub struct ServiceConfig {
    pub KEYS_FOLDER: String,
}

impl ServiceConfig {
    fn load_from_env() -> EnvResult<ServiceConfig> {
        Ok(ServiceConfig {
            KEYS_FOLDER: get("KEYS_FOLDER").unwrap_or_else(|_| "./keys".into()),
        })
    }
}
