//! Checks GitHub for a newer release of Gitout and installs it over the running copy.
//!
//! The check asks GitHub's public API for the latest release. Installing downloads this platform's
//! archive, checks it against the release's `SHA256SUMS.txt`, unpacks it next to the running copy and
//! swaps it in: the binary on Linux and Windows (the running `.exe` is renamed aside first, which
//! Windows allows), the whole `Gitout.app` on macOS. Nothing is changed unless every step before the
//! swap succeeded.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};

/// Where releases are published.
pub const API: &str = "https://api.github.com/repos/h77ps/Gitout/releases/latest";
/// The page listing every release, for when Gitout cannot update itself.
pub const RELEASES_PAGE: &str = "https://github.com/h77ps/Gitout/releases/latest";

/// The running version.
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// `major.minor.patch` from `1.2.3` or `v1.2.3` (anything after a `-` or `+` is ignored).
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches('v');
    let s = s.split(['-', '+']).next()?;
    let mut parts = s.split('.').map(|p| p.parse::<u64>().ok());
    let v = (parts.next()??, parts.next()??, parts.next().unwrap_or(Some(0))?);
    parts.next().is_none().then_some(v)
}

/// Whether `latest` is a newer version than `current`.
pub fn is_newer(current: &str, latest: &str) -> bool {
    matches!((parse_version(current), parse_version(latest)), (Some(c), Some(l)) if l > c)
}

/// The end of the archive name built for this platform, if releases have one.
pub fn asset_suffix() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("-macos-universal.zip")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("-x86_64-windows.zip")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("-x86_64-linux.tar.gz")
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// The latest release, as GitHub describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    /// The release notes (Markdown).
    pub notes: String,
    /// The release's web page.
    pub page: String,
    /// This platform's archive, if the release has one.
    pub archive: Option<Asset>,
    /// `SHA256SUMS.txt`, if the release has it.
    pub sums: Option<Asset>,
}

impl Release {
    /// Whether Gitout can download and install this release by itself.
    pub fn installable(&self) -> bool {
        self.archive.is_some() && self.sums.is_some()
    }
}

/// Reads GitHub's answer for a release, picking the archive whose name ends with `suffix`.
pub fn parse_release(json: &str, suffix: Option<&str>) -> Result<Release> {
    let v: serde_json::Value = serde_json::from_str(json).context("GitHub's answer is not JSON")?;
    let tag = v["tag_name"].as_str().ok_or_else(|| anyhow!("GitHub's answer has no release tag"))?;
    if parse_version(tag).is_none() {
        bail!("the latest release's tag {tag} is not a version");
    }
    let assets: Vec<Asset> = v["assets"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|a| {
                    Some(Asset {
                        name: a["name"].as_str()?.to_string(),
                        url: a["browser_download_url"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let find = |f: &dyn Fn(&str) -> bool| assets.iter().find(|a| f(&a.name)).cloned();
    Ok(Release {
        version: tag.trim_start_matches('v').to_string(),
        notes: v["body"].as_str().unwrap_or_default().trim().to_string(),
        page: v["html_url"].as_str().unwrap_or(RELEASES_PAGE).to_string(),
        archive: suffix.and_then(|s| find(&|n| n.starts_with("gitout-") && n.ends_with(s))),
        sums: find(&|n| n == "SHA256SUMS.txt"),
    })
}

/// The checksum `SHA256SUMS.txt` lists for `name` (lines of `<hex>  <name>`).
pub fn expected_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (hex, file) = l.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name).then(|| hex.to_ascii_lowercase())
    })
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        // ring has no post-quantum key exchange yet (hence deprecated); aws-lc does not cross-build with MinGW
        .unversioned_rustls_crypto_provider(Arc::new({
            #[allow(deprecated)]
            rustls::crypto::ring::default_provider()
        }))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        // a generic name: GitHub's API refuses requests without one
        .user_agent(format!("Gitout/{}", current()))
        .build()
        .new_agent()
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    let resp = agent()
        .get(url)
        .header("Accept", "application/vnd.github+json, application/octet-stream;q=0.9, */*;q=0.8")
        .call()
        .map_err(|e| anyhow!("{e}"))
        .with_context(|| format!("could not reach {}", host(url)))?;
    let mut bytes = Vec::new();
    resp.into_body().into_reader().take(limit).read_to_end(&mut bytes).context("the download stopped")?;
    Ok(bytes)
}

fn host(url: &str) -> &str {
    url.split("://").nth(1).and_then(|r| r.split('/').next()).unwrap_or(url)
}

/// Asks `api` (normally [`API`]) for the latest release.
pub fn fetch_latest(api: &str) -> Result<Release> {
    let body = get(api, 4 << 20)?;
    parse_release(&String::from_utf8_lossy(&body), asset_suffix())
}

/// Downloads the release's archive and checks it against `SHA256SUMS.txt`.
pub fn download(release: &Release) -> Result<(String, Vec<u8>)> {
    let (Some(archive), Some(sums)) = (&release.archive, &release.sums) else {
        bail!("this release has no download for {} {}", std::env::consts::OS, std::env::consts::ARCH);
    };
    let sums = String::from_utf8_lossy(&get(&sums.url, 1 << 20)?).into_owned();
    let want =
        expected_sum(&sums, &archive.name).ok_or_else(|| anyhow!("SHA256SUMS.txt does not list {}", archive.name))?;
    let bytes = get(&archive.url, 512 << 20)?;
    let got = sha256_hex(&bytes);
    if got != want {
        bail!("{} is damaged: its checksum does not match SHA256SUMS.txt", archive.name);
    }
    Ok((archive.name.clone(), bytes))
}

/// What the update replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The executable (Linux, Windows).
    Exe(PathBuf),
    /// The application bundle the executable is in (macOS).
    Bundle(PathBuf),
}

impl Target {
    /// The running copy.
    pub fn current() -> Result<Target> {
        let exe = std::env::current_exe().context("cannot tell where Gitout is")?;
        let exe = exe.canonicalize().unwrap_or(exe);
        if cfg!(target_os = "macos")
            && let Some(app) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app"))
        {
            return Ok(Target::Bundle(app.to_path_buf()));
        }
        Ok(Target::Exe(exe))
    }

    fn path(&self) -> &Path {
        match self {
            Target::Exe(p) | Target::Bundle(p) => p,
        }
    }

    /// The copy put aside during an update, removed afterwards (on Windows, by the next start).
    fn aside(&self) -> PathBuf {
        let mut name = self.path().file_name().unwrap_or_default().to_os_string();
        name.push(".old");
        self.path().with_file_name(name)
    }

    /// Removes what an earlier update put aside.
    pub fn clean_up(&self) {
        let old = self.aside();
        let _ = if old.is_dir() { std::fs::remove_dir_all(&old) } else { std::fs::remove_file(&old) };
    }
}

/// Unpacks a `.tar.gz` or `.zip` into `dest`.
fn unpack(name: &str, bytes: &[u8], dest: &Path) -> Result<()> {
    if name.ends_with(".tar.gz") {
        tar::Archive::new(flate2::read::GzDecoder::new(bytes)).unpack(dest).context("cannot unpack the archive")
    } else if name.ends_with(".zip") {
        zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .and_then(|mut z| z.extract(dest))
            .context("cannot unpack the archive")
    } else {
        bail!("{name} is not an archive Gitout knows")
    }
}

/// The first entry under `dir` named `name` that is a directory (or a file), searched breadth first.
fn find(dir: &Path, name: &std::ffi::OsStr, want_dir: bool) -> Option<PathBuf> {
    let mut queue = vec![dir.to_path_buf()];
    while !queue.is_empty() {
        let mut next = Vec::new();
        for d in queue {
            for e in std::fs::read_dir(&d).ok()?.flatten() {
                let p = e.path();
                let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                if p.file_name() == Some(name) && is_dir == want_dir {
                    return Some(p);
                }
                if is_dir {
                    next.push(p);
                }
            }
        }
        queue = next;
    }
    None
}

/// Replaces `target` with the copy in the archive. Returns what to start to run the new version.
pub fn install(name: &str, bytes: &[u8], target: &Target) -> Result<PathBuf> {
    let path = target.path();
    let parent = path.parent().ok_or_else(|| anyhow!("{} has no folder", path.display()))?;
    let file_name = path.file_name().ok_or_else(|| anyhow!("{} has no name", path.display()))?;
    // unpacked beside the target, so the swap is a rename on the same disk
    let work = tempfile::Builder::new()
        .prefix(".gitout-update-")
        .tempdir_in(parent)
        .map_err(|e| permission_hint(e.into(), parent))?;
    unpack(name, bytes, work.path())?;
    let new = match target {
        Target::Exe(_) => find(work.path(), file_name, false),
        // the bundle may have been renamed: take the archive's only .app
        Target::Bundle(_) => std::fs::read_dir(work.path())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir() && p.extension().is_some_and(|e| e == "app")),
    }
    .ok_or_else(|| anyhow!("the archive has no {}", file_name.to_string_lossy()))?;
    #[cfg(unix)]
    if let Target::Exe(_) = target {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
    }
    target.clean_up();
    let aside = target.aside();
    std::fs::rename(path, &aside).map_err(|e| permission_hint(e.into(), parent))?;
    if let Err(e) = std::fs::rename(&new, path) {
        // put the old copy back
        let _ = std::fs::rename(&aside, path);
        return Err(permission_hint(e.into(), parent));
    }
    // fails for the running .exe on Windows: the next start removes it
    target.clean_up();
    Ok(match target {
        Target::Exe(p) => p.clone(),
        Target::Bundle(p) => p.clone(),
    })
}

fn permission_hint(e: anyhow::Error, dir: &Path) -> anyhow::Error {
    let denied = e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    if denied {
        anyhow!(
            "Gitout may not change files in {}: download the new version from the release page instead",
            dir.display()
        )
    } else {
        e
    }
}

/// Starts the copy `install` put in place, as a new process.
pub fn launch(path: &Path) -> std::io::Result<()> {
    if path.extension().is_some_and(|e| e == "app") {
        std::process::Command::new("open").arg("-n").arg(path).spawn()?;
    } else {
        std::process::Command::new(path).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// An archive named like `name` holding a new `gitout` (or `gitout.exe`), and an old copy to replace
    /// in a temporary folder.
    pub(crate) fn fake_install(name: &str) -> (Vec<u8>, Target, tempfile::TempDir) {
        let exe_name = if cfg!(windows) { "gitout.exe" } else { "gitout" };
        let inner = format!("gitout-x/{exe_name}");
        let archive = if name.ends_with(".zip") { zip_of(&[(&inner, b"new")]) } else { tar_gz(&[(&inner, b"new")]) };
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(exe_name);
        std::fs::write(&exe, "old").unwrap();
        (archive, Target::Exe(exe), dir)
    }

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(parse_version("v0.16.0"), Some((0, 16, 0)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("1.2.3-beta"), Some((1, 2, 3)));
        assert_eq!(parse_version("1.2.3.4"), None);
        assert_eq!(parse_version("latest"), None);
        assert!(is_newer("0.9.0", "0.10.0"));
        assert!(is_newer("0.16.0", "v0.16.1"));
        assert!(!is_newer("0.16.0", "0.16.0"));
        assert!(!is_newer("0.16.0", "0.15.9"));
        assert!(!is_newer("0.16.0", "nonsense"));
    }

    fn release_json(base: &str) -> String {
        serde_json::json!({
            "tag_name": "v0.17.0",
            "html_url": format!("{base}/page"),
            "body": "## What's new\n- things\n",
            "assets": [
                {"name": "gitout-0.17.0-x86_64-linux.tar.gz", "browser_download_url": format!("{base}/linux")},
                {"name": "gitout-0.17.0-x86_64-windows.zip", "browser_download_url": format!("{base}/windows")},
                {"name": "gitout-0.17.0-macos-universal.zip", "browser_download_url": format!("{base}/mac")},
                {"name": "SHA256SUMS.txt", "browser_download_url": format!("{base}/sums")},
            ]
        })
        .to_string()
    }

    #[test]
    fn a_release_gives_its_version_notes_and_this_platforms_archive() {
        let r = parse_release(&release_json("https://x"), Some("-x86_64-windows.zip")).unwrap();
        assert_eq!(r.version, "0.17.0");
        assert_eq!(r.notes, "## What's new\n- things");
        assert_eq!(r.page, "https://x/page");
        assert_eq!(r.archive.as_ref().unwrap().url, "https://x/windows");
        assert_eq!(r.sums.as_ref().unwrap().url, "https://x/sums");
        assert!(r.installable());
        // a platform without an archive can only be pointed to the page
        let r = parse_release(&release_json("https://x"), None).unwrap();
        assert!(r.archive.is_none() && !r.installable());
        assert!(parse_release("{\"tag_name\": \"nightly\"}", None).is_err());
        assert!(parse_release("<html>", None).is_err());
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let sums = "ABC123  gitout-1-x86_64-linux.tar.gz\ndef456 *gitout-1-x86_64-windows.zip\n";
        assert_eq!(expected_sum(sums, "gitout-1-x86_64-linux.tar.gz").as_deref(), Some("abc123"));
        assert_eq!(expected_sum(sums, "gitout-1-x86_64-windows.zip").as_deref(), Some("def456"));
        assert_eq!(expected_sum(sums, "gitout-1-macos-universal.zip"), None);
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut t = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
        for (path, data) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_cksum();
            t.append_data(&mut h, path, *data).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (path, data) in files {
            z.start_file(*path, zip::write::SimpleFileOptions::default().unix_permissions(0o755)).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> =
            std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    #[test]
    fn the_linux_binary_is_replaced_from_the_tarball() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("gitout");
        std::fs::write(&exe, "old").unwrap();
        let archive = tar_gz(&[
            ("gitout-0.17.0-x86_64-linux/README.md", b"readme"),
            ("gitout-0.17.0-x86_64-linux/gitout", b"new"),
        ]);
        let run = install("gitout-0.17.0-x86_64-linux.tar.gz", &archive, &Target::Exe(exe.clone())).unwrap();
        assert_eq!(run, exe);
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(leftovers(dir.path()), ["gitout"], "no work folder or old copy is left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        }
    }

    #[test]
    fn the_windows_exe_is_replaced_from_the_zip() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("gitout.exe");
        std::fs::write(&exe, "old").unwrap();
        // left by an earlier update that could not remove the running copy
        std::fs::write(dir.path().join("gitout.exe.old"), "older").unwrap();
        let archive = zip_of(&[("gitout-0.17.0-x86_64-windows/gitout.exe", b"new")]);
        install("gitout-0.17.0-x86_64-windows.zip", &archive, &Target::Exe(exe.clone())).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(leftovers(dir.path()), ["gitout.exe"]);
    }

    #[test]
    fn the_mac_app_bundle_is_replaced_whole() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Gitout.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/MacOS/gitout"), "old").unwrap();
        std::fs::write(app.join("Contents/stale.txt"), "only in the old app").unwrap();
        let archive = zip_of(&[
            ("Gitout.app/Contents/MacOS/gitout", b"new"),
            ("Gitout.app/Contents/Info.plist", b"plist"),
            ("README.md", b"readme"),
        ]);
        let run = install("gitout-0.17.0-macos-universal.zip", &archive, &Target::Bundle(app.clone())).unwrap();
        assert_eq!(run, app);
        assert_eq!(std::fs::read_to_string(app.join("Contents/MacOS/gitout")).unwrap(), "new");
        assert!(!app.join("Contents/stale.txt").exists());
        assert_eq!(leftovers(dir.path()), ["Gitout.app"]);
    }

    #[test]
    fn a_broken_archive_leaves_the_running_copy_alone() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("gitout");
        std::fs::write(&exe, "old").unwrap();
        let wrong = tar_gz(&[("gitout-0.17.0/something-else", b"x")]);
        assert!(install("a.tar.gz", &wrong, &Target::Exe(exe.clone())).is_err());
        assert!(install("a.tar.gz", b"not gzip", &Target::Exe(exe.clone())).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
        assert_eq!(leftovers(dir.path()), ["gitout"]);
    }

    /// Serves `files` (path → body) over plain HTTP until the test ends; returns the base URL.
    pub(crate) fn serve(files: Vec<(String, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                }
                let mut stream = stream;
                match files.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => {
                        write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        )
                        .unwrap();
                        stream.write_all(body).unwrap();
                    }
                    None => write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .unwrap(),
                }
            }
        });
        base
    }

    /// Against the real GitHub release (network): `cargo test -p gitout -- --ignored real_release`.
    #[test]
    #[ignore = "uses the network"]
    fn real_release_downloads_checks_and_installs() {
        let release = fetch_latest(API).unwrap();
        assert!(parse_version(&release.version).is_some());
        let Some(_) = asset_suffix() else { return };
        let (name, bytes) = download(&release).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let target = if name.ends_with("macos-universal.zip") {
            let app = dir.path().join("Gitout.app");
            std::fs::create_dir_all(&app).unwrap();
            Target::Bundle(app)
        } else {
            let exe = dir.path().join(if cfg!(windows) { "gitout.exe" } else { "gitout" });
            std::fs::write(&exe, "old").unwrap();
            Target::Exe(exe)
        };
        let run = install(&name, &bytes, &target).unwrap();
        assert!(std::fs::metadata(&run).unwrap().len() > 1_000_000 || run.is_dir());
        eprintln!("installed {} ({name}, {} bytes) at {}", release.version, bytes.len(), run.display());
    }

    #[test]
    fn checking_downloading_and_installing_from_a_server() {
        let suffix = asset_suffix().unwrap_or("-x86_64-linux.tar.gz");
        let name = format!("gitout-0.17.0{suffix}");
        let exe_name = if cfg!(windows) { "gitout.exe" } else { "gitout" };
        let archive = if name.ends_with(".zip") {
            zip_of(&[(&format!("gitout-0.17.0/{exe_name}"), b"new")])
        } else {
            tar_gz(&[(&format!("gitout-0.17.0/{exe_name}"), b"new")])
        };
        let good_sums = format!("{}  {name}\n", sha256_hex(&archive));
        let bad_sums = format!("{}  {name}\n", sha256_hex(b"something else"));
        let base = serve(vec![
            ("/archive".into(), archive),
            ("/sums".into(), good_sums.into_bytes()),
            ("/bad-sums".into(), bad_sums.into_bytes()),
        ]);
        let json = serde_json::json!({
            "tag_name": "v0.17.0",
            "html_url": format!("{base}/page"),
            "assets": [
                {"name": name, "browser_download_url": format!("{base}/archive")},
                {"name": "SHA256SUMS.txt", "browser_download_url": format!("{base}/sums")},
            ]
        })
        .to_string();
        let mut release = parse_release(&json, Some(suffix)).unwrap();
        // fetch_latest reads the same answer from the server
        let api = serve(vec![("/latest".into(), json.clone().into_bytes())]);
        assert_eq!(fetch_latest(&format!("{api}/latest")).unwrap().version, "0.17.0");
        assert!(fetch_latest(&format!("{api}/missing")).is_err());

        let (got_name, bytes) = download(&release).unwrap();
        assert_eq!(got_name, name);
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join(exe_name);
        std::fs::write(&exe, "old").unwrap();
        install(&got_name, &bytes, &Target::Exe(exe.clone())).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");

        // an archive that does not match its checksum is refused
        release.sums.as_mut().unwrap().url = format!("{base}/bad-sums");
        let err = download(&release).unwrap_err().to_string();
        assert!(err.contains("checksum"), "{err}");
    }
}
