//! Downloads and manages a user-local llama.cpp runtime.

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Cursor},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    process::Stdio,
};
use thiserror::Error;
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    time::{Duration, sleep},
};

pub const LLAMA_CPP_VERSION: &str = "b6030";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeInfo {
    pub version: String,
    pub path: PathBuf,
    pub source: String,
    pub sha256: String,
}

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub model: PathBuf,
    pub context_size: u32,
    pub threads: u32,
    pub gpu_layers: i32,
}

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("no official llama.cpp binary exists for {0}/{1}")]
    UnsupportedPlatform(&'static str, &'static str),
    #[error("download failed: {0}")]
    Download(String),
    #[error("llama.cpp archive checksum mismatch")]
    Checksum,
    #[error("invalid llama.cpp archive: {0}")]
    Archive(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ReleaseAsset {
    name: &'static str,
    sha256: &'static str,
}

fn release_asset(os: &'static str, arch: &'static str) -> Result<ReleaseAsset, RuntimeError> {
    let asset = match (os, arch) {
        ("linux", "x86_64") => ReleaseAsset {
            name: "llama-b6030-bin-ubuntu-x64.zip",
            sha256: "fe5213b501110fb50908dcf44b8bf249fe96e30be8554455cf04172325ae6de1",
        },
        ("macos", "aarch64") => ReleaseAsset {
            name: "llama-b6030-bin-macos-arm64.zip",
            sha256: "5e1a0a1363b3d61b77a5f422946884853d3d08612599296cbfaa012bec17a4d9",
        },
        ("macos", "x86_64") => ReleaseAsset {
            name: "llama-b6030-bin-macos-x64.zip",
            sha256: "48ddcbec7d38d04b030f21d53b14923fca25a33630e554c59c5d1815bf038baa",
        },
        ("windows", "x86_64") => ReleaseAsset {
            name: "llama-b6030-bin-win-cpu-x64.zip",
            sha256: "dc3684d6e3e7ac050526f5e4de7a3b155bec26bc0ee0b847ce981e7af8a561fe",
        },
        ("windows", "aarch64") => ReleaseAsset {
            name: "llama-b6030-bin-win-cpu-arm64.zip",
            sha256: "71a5abf5b80ff1afd157d529e730886e4b1891fead5de80fcc7aa3fce44dbb96",
        },
        _ => return Err(RuntimeError::UnsupportedPlatform(os, arch)),
    };
    Ok(asset)
}

pub struct LlamaCppManager {
    managed_root: PathBuf,
    child: Option<Child>,
}

impl LlamaCppManager {
    #[must_use]
    pub fn discover() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths)
                .map(|path| path.join(executable()))
                .find(|path| path.is_file())
        }) {
            return Some(path);
        }
        Self::managed_root().and_then(|root| find_file(&root, executable()))
    }

    #[must_use]
    pub fn managed_root() -> Option<PathBuf> {
        ProjectDirs::from("dev", "jxhn", "jxhn").map(|dirs| {
            dirs.data_dir()
                .join("runtimes/llama.cpp")
                .join(LLAMA_CPP_VERSION)
        })
    }

    #[must_use]
    pub fn managed_binary() -> Option<PathBuf> {
        Self::managed_root().and_then(|root| find_file(&root, executable()))
    }

    #[must_use]
    pub fn new() -> Option<Self> {
        Some(Self {
            managed_root: Self::managed_root()?,
            child: None,
        })
    }

    /// Describes the pinned official binary installation.
    ///
    /// # Errors
    /// Returns an error when llama.cpp publishes no binary for this platform.
    pub fn install_plan(&self) -> Result<String, RuntimeError> {
        let asset = release_asset(std::env::consts::OS, std::env::consts::ARCH)?;
        Ok(format!(
            "version: {LLAMA_CPP_VERSION}\npath: {}\nsource: {}\nsha256: {}\nmethod: verified official release binary",
            self.managed_root.display(),
            release_url(asset.name),
            asset.sha256,
        ))
    }

    /// Downloads and verifies the pinned official release binary.
    ///
    /// # Errors
    /// Returns an error for unsupported platforms, network failures, checksum
    /// mismatches, malformed archives, or filesystem failures.
    pub async fn install(&self) -> Result<RuntimeInfo, RuntimeError> {
        if let Some(path) = Self::managed_binary() {
            return Ok(read_info(&self.managed_root).unwrap_or(RuntimeInfo {
                version: LLAMA_CPP_VERSION.into(),
                path,
                source: "managed".into(),
                sha256: String::new(),
            }));
        }
        let asset = release_asset(std::env::consts::OS, std::env::consts::ARCH)?;
        let url = release_url(asset.name);
        let bytes = reqwest::Client::new()
            .get(&url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| RuntimeError::Download(error.to_string()))?
            .bytes()
            .await
            .map_err(|error| RuntimeError::Download(error.to_string()))?;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        if digest != asset.sha256 {
            return Err(RuntimeError::Checksum);
        }
        let root = self.managed_root.clone();
        let archive = bytes.to_vec();
        tokio::task::spawn_blocking(move || extract_archive(&archive, &root))
            .await
            .map_err(|error| RuntimeError::Archive(error.to_string()))??;
        let path = Self::managed_binary().ok_or_else(|| {
            RuntimeError::Archive(format!("{} missing after extraction", executable()))
        })?;
        make_executable(&path)?;
        let info = RuntimeInfo {
            version: LLAMA_CPP_VERSION.into(),
            path,
            source: url,
            sha256: digest,
        };
        fs::write(
            self.managed_root.join("runtime.json"),
            serde_json::to_vec_pretty(&info)?,
        )?;
        Ok(info)
    }

    /// Starts llama-server on an ephemeral loopback port.
    ///
    /// # Errors
    /// Returns an error when spawning fails, the process exits, or readiness
    /// times out.
    pub async fn start(&mut self, binary: &Path, config: &ServerConfig) -> io::Result<SocketAddr> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        drop(listener);
        fs::create_dir_all(self.managed_root.join("logs"))?;
        let log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.managed_root.join("logs/llama-server.log"))?;
        let mut command = Command::new(binary);
        command
            .args(server_args(config, port))
            .stdout(Stdio::from(log.try_clone()?))
            .stderr(Stdio::from(log))
            .kill_on_drop(true);
        self.child = Some(command.spawn()?);
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        let health = format!("http://{address}/health");
        for _ in 0..300 {
            if reqwest::get(&health)
                .await
                .is_ok_and(|response| response.status().is_success())
            {
                return Ok(address);
            }
            if self
                .child
                .as_mut()
                .is_some_and(|child| child.try_wait().ok().flatten().is_some())
            {
                return Err(io::Error::other("llama-server exited before ready"));
            }
            sleep(Duration::from_millis(100)).await;
        }
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "llama-server readiness timeout",
        ))
    }

    /// Stops the managed llama-server process.
    ///
    /// # Errors
    /// Returns an error when process termination fails.
    pub async fn stop(&mut self) -> io::Result<()> {
        if let Some(mut child) = self.child.take() {
            child.kill().await?;
            child.wait().await?;
        }
        Ok(())
    }
}

fn release_url(name: &str) -> String {
    format!("https://github.com/ggml-org/llama.cpp/releases/download/{LLAMA_CPP_VERSION}/{name}")
}

fn extract_archive(bytes: &[u8], root: &Path) -> Result<(), RuntimeError> {
    let temporary = root.with_extension("installing");
    if temporary.exists() {
        fs::remove_dir_all(&temporary)?;
    }
    fs::create_dir_all(&temporary)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| RuntimeError::Archive(error.to_string()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| RuntimeError::Archive(error.to_string()))?;
        let enclosed = entry
            .enclosed_name()
            .ok_or_else(|| RuntimeError::Archive("archive path traversal".into()))?;
        let destination = temporary.join(enclosed);
        if entry.is_dir() {
            fs::create_dir_all(destination)?;
        } else {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = fs::File::create(destination)?;
            io::copy(&mut entry, &mut output)?;
        }
    }
    if root.exists() {
        fs::remove_dir_all(root)?;
    }
    fs::rename(temporary, root)?;
    Ok(())
}

fn read_info(root: &Path) -> Option<RuntimeInfo> {
    serde_json::from_slice(&fs::read(root.join("runtime.json")).ok()?).ok()
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.file_name().is_some_and(|file| file == name) {
            return Some(path);
        }
        if path.is_dir()
            && let Some(found) = find_file(&path, name)
        {
            return Some(found);
        }
    }
    None
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)?.permissions();
    permissions.set_mode(permissions.mode() | 0o755);
    fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> io::Result<()> {
    Ok(())
}

fn executable() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

#[must_use]
pub fn server_args(config: &ServerConfig, port: u16) -> Vec<String> {
    vec![
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "--model".into(),
        config.model.display().to_string(),
        "--ctx-size".into(),
        config.context_size.to_string(),
        "--threads".into(),
        config.threads.to_string(),
        "--n-gpu-layers".into(),
        config.gpu_layers.to_string(),
    ]
}

// Rust guideline compliant 2026-02-21

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_force_loopback() {
        let args = server_args(
            &ServerConfig {
                model: "m.gguf".into(),
                context_size: 8192,
                threads: 4,
                gpu_layers: 0,
            },
            1234,
        );
        assert_eq!(&args[..4], ["--host", "127.0.0.1", "--port", "1234"]);
    }

    #[test]
    fn current_linux_asset_is_pinned() {
        let asset = release_asset("linux", "x86_64").unwrap();
        assert_eq!(asset.name, "llama-b6030-bin-ubuntu-x64.zip");
        assert_eq!(asset.sha256.len(), 64);
    }

    #[test]
    fn unsupported_platform_is_rejected() {
        assert!(release_asset("linux", "mips").is_err());
    }
}
