//! Keeping SharkStream up to date.
//!
//! The latest version is looked up in GitHub Releases. It comes as its
//! installer, checked against the SHA-256 GitHub gives for it (the asset's
//! `digest`), which replaces SharkStream and opens it again. Same way as the
//! rest of the family.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::i18n::{tr, trf};
use crate::paths;

const REPO: &str = "KyoSharkCode/SharkStream";
/// Points SharkStream to another server that answers like GitHub (tests and trials).
const SERVER_VAR: &str = "SHARKSTREAM_SERVIDOR";
/// The answer of GitHub is a few kB.
const TEXT_LIMIT: u64 = 1024 * 1024;
/// The installer is about 180 MB: anything far bigger is not it.
const INSTALLER_LIMIT: u64 = 1024 * 1024 * 1024;
/// Arguments for the installer (Inno Setup): its progress window, no questions,
/// and (`/ABRIR`, ours: see `installer/SharkStream.iss`) SharkStream opens again.
const INSTALLER_ARGS: [&str; 5] = ["/SP-", "/SILENT", "/NOCANCEL", "/NORESTART", "/ABRIR=1"];

// ---- Versions ----

/// The numbers of a version such as `0.1.10` or `v0.1.10-dev`, and whether it
/// is a final one (nothing after the numbers).
fn parse_version(text: &str) -> Option<(Vec<u64>, bool)> {
    let text = without_v(text);
    let numeric = text.split(['-', '+', ' ']).next()?;
    let parts: Option<Vec<u64>> = numeric.split('.').map(|part| part.parse().ok()).collect();
    parts.map(|parts| (parts, numeric.len() == text.len()))
}

/// Whether `candidate` is later than `current`. A final version is later than
/// its trials (`0.1.3` than `0.1.3-dev`); text that is not a version, never.
fn is_newer(candidate: &str, current: &str) -> bool {
    let (Some((mut a, a_final)), Some((mut b, b_final))) = (parse_version(candidate), parse_version(current)) else {
        return false;
    };
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    (a, a_final) > (b, b_final)
}

fn without_v(tag: &str) -> &str {
    let tag = tag.trim();
    tag.strip_prefix(['v', 'V']).unwrap_or(tag)
}

// ---- Releases ----

/// Where releases are looked up and where their files may come from.
#[derive(Clone, Debug)]
pub struct Server {
    api: String,
    downloads: String,
}

impl Server {
    /// GitHub, unless [`SERVER_VAR`] names another server.
    pub fn from_env() -> Server {
        match std::env::var(SERVER_VAR) {
            Ok(server) if !server.trim().is_empty() => Server::single(server.trim()),
            _ => Server { api: "https://api.github.com".into(), downloads: "https://github.com".into() },
        }
    }

    /// One server playing both roles.
    fn single(server: &str) -> Server {
        let server = server.trim_end_matches('/').to_string();
        Server { api: server.clone(), downloads: server }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Installer {
    name: String,
    url: String,
    size: u64,
    /// In lowercase.
    sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the leading `v`.
    pub version: String,
    /// The page of the release on GitHub.
    pub page: String,
    installer: Option<Installer>,
}

/// Reads the JSON of a GitHub release.
fn parse_release(json: &str) -> Option<Release> {
    let value: Value = serde_json::from_str(json).ok()?;
    let version = without_v(value.get("tag_name")?.as_str()?).to_string();
    let name = format!("SharkStream-{version}-Setup.exe");
    let installer = value.get("assets").and_then(Value::as_array).and_then(|assets| {
        let asset = assets.iter().find(|asset| asset.get("name").and_then(Value::as_str) == Some(name.as_str()))?;
        Some(Installer {
            url: asset.get("browser_download_url")?.as_str()?.to_string(),
            size: asset.get("size")?.as_u64()?,
            sha256: asset
                .get("digest")
                .and_then(Value::as_str)
                .and_then(|digest| digest.strip_prefix("sha256:"))
                .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .map(str::to_ascii_lowercase),
            name,
        })
    });
    let page = value.get("html_url").and_then(Value::as_str).unwrap_or_default().to_string();
    Some(Release { version, page, installer })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent(concat!("SharkStream/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn get(url: &str) -> Result<ureq::Body, String> {
    let response = agent().get(url).call().map_err(|_| no_connection())?;
    match response.status().as_u16() {
        200 => Ok(response.into_body()),
        code => Err(trf(
            "El servidor respondió con un error ({}). Inténtalo más tarde.",
            "The server answered with an error ({}). Try later.",
            &[&code.to_string()],
        )),
    }
}

fn no_connection() -> String {
    tr("No se pudo conectar. ¿Hay conexión a internet?", "Could not connect. Is there an internet connection?").into()
}

/// The latest version published, if it is newer than this one.
pub fn look_up(server: &Server) -> Result<Option<Release>, String> {
    let mut body = get(&format!("{}/repos/{REPO}/releases/latest", server.api))?;
    let json = body.with_config().limit(TEXT_LIMIT).read_to_string().map_err(|_| no_connection())?;
    let release = parse_release(&json).ok_or_else(|| {
        tr("La respuesta de GitHub no se entiende.", "The answer of GitHub makes no sense.").to_string()
    })?;
    Ok(is_newer(&release.version, env!("CARGO_PKG_VERSION")).then_some(release))
}

// ---- The installer ----

/// Where the installer is downloaded.
pub fn folder() -> PathBuf {
    paths::data_dir().join("actualizacion")
}

/// Downloads the installer of `release` into `folder` and checks it. `go_on` is
/// told the bytes received and the total, and stops the download by answering
/// `false`: then `Ok(None)` comes back.
pub fn download(
    server: &Server,
    release: &Release,
    folder: &Path,
    mut go_on: impl FnMut(u64, u64) -> bool,
) -> Result<Option<PathBuf>, String> {
    let by_hand = |spanish: &str, english: &str| {
        format!("{} {}", tr(spanish, english), tr("Descárgala desde la web.", "Get it from the website."))
    };
    let installer = release
        .installer
        .as_ref()
        .ok_or_else(|| by_hand("Esta versión no trae instalador.", "This version has no installer."))?;
    let allowed = format!("{}/{REPO}/releases/download/", server.downloads);
    if !installer.url.starts_with(&allowed) || installer.size == 0 || installer.size > INSTALLER_LIMIT {
        return Err(by_hand(
            "El instalador no viene de donde debe.",
            "The installer does not come from where it should.",
        ));
    }
    let sha256 = installer.sha256.as_deref().ok_or_else(|| {
        by_hand("Esta versión no se puede comprobar desde aquí.", "This version cannot be checked from here.")
    })?;

    let file = folder.join(&installer.name);
    // A file with the final name is always complete and checked.
    let partial = folder.join(format!("{}.parcial", installer.name));
    let result = fetch(installer, sha256, &partial, &mut go_on).and_then(|complete| {
        if !complete {
            return Ok(None);
        }
        let _ = fs::remove_file(&file);
        fs::rename(&partial, &file).map_err(disk)?;
        Ok(Some(file))
    });
    if !matches!(result, Ok(Some(_))) {
        let _ = fs::remove_file(&partial);
    }
    result
}

fn disk(error: std::io::Error) -> String {
    trf("No se pudo guardar la descarga: {}", "Could not save the download: {}", &[&error.to_string()])
}

/// `Ok(false)` if `go_on` stopped it.
fn fetch(
    installer: &Installer,
    sha256: &str,
    partial: &Path,
    go_on: &mut impl FnMut(u64, u64) -> bool,
) -> Result<bool, String> {
    let corrupt = |detail: &str| {
        trf(
            "La descarga no es correcta ({}). Inténtalo de nuevo.",
            "The download is not right ({}). Try again.",
            &[detail],
        )
    };
    if let Some(folder) = partial.parent() {
        fs::create_dir_all(folder).map_err(disk)?;
    }
    if !go_on(0, installer.size) {
        return Ok(false);
    }
    let mut reader = get(&installer.url)?.into_with_config().limit(installer.size.saturating_add(1)).reader();
    let mut file = fs::File::create(partial).map_err(disk)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 256 * 1024];
    let mut received = 0u64;
    loop {
        let count = reader.read(&mut buffer).map_err(|_| no_connection())?;
        if count == 0 {
            break;
        }
        received += count as u64;
        if received > installer.size {
            return Err(corrupt(tr("pesa más de lo anunciado", "it is bigger than announced")));
        }
        hasher.update(&buffer[..count]);
        file.write_all(&buffer[..count]).map_err(disk)?;
        if !go_on(received, installer.size) {
            return Ok(false);
        }
    }
    file.flush().map_err(disk)?;
    if received != installer.size {
        return Err(corrupt(tr("está incompleta", "it is incomplete")));
    }
    let hash: String = hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if hash != sha256 {
        return Err(corrupt(tr("su huella no coincide", "its fingerprint does not match")));
    }
    Ok(true)
}

/// Whether this SharkStream was installed with its installer, which leaves its
/// uninstaller in the main folder. A portable copy is updated by hand.
pub fn installed_copy(executable: &Path) -> bool {
    paths::install_base(executable).is_some_and(|base| base.join("unins000.exe").is_file())
}

/// Starts the installer. SharkStream must be closing, with the engine stopped.
pub fn start_installer(installer: &Path) -> std::io::Result<()> {
    let mut command = std::process::Command::new(installer);
    command.args(INSTALLER_ARGS);
    // Not the folder of the engine, which is about to be replaced.
    if let Some(folder) = installer.parent() {
        command.current_dir(folder);
    }
    command.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.9", "0.1.9"));
        assert!(!is_newer("0.1", "0.1.0"));
        assert!(!is_newer("0.1.8", "0.1.9"));
        // A trial gives way to its final version, and never the other way round.
        assert!(is_newer("0.1.3", "0.1.3-dev"));
        assert!(!is_newer("0.1.2", "0.1.3-dev"));
        assert!(!is_newer("0.1.3-dev", "0.1.3"));
        assert!(!is_newer("ultima", "0.1.0"));
        assert!(!is_newer("", "0.1.0"));
    }

    fn sha256(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Answers `installer` to everything but the API, which gives a version
    /// 99.0.0 whose installer should have the hash `hash`.
    fn serve(installer: &'static [u8], hash: String) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = Server::single(&address);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap() > 2 {
                    line.clear();
                }
                let body = if request.contains("/releases/latest") {
                    format!(
                        r#"{{"tag_name":"v99.0.0","html_url":"https://github.com/x","assets":[
                            {{"name":"otro.zip","browser_download_url":"x","size":1}},
                            {{"name":"SharkStream-99.0.0-Setup.exe","size":{},"digest":"sha256:{hash}",
                              "browser_download_url":"{address}/{REPO}/releases/download/v99.0.0/a.exe"}}]}}"#,
                        installer.len()
                    )
                    .into_bytes()
                } else {
                    installer.to_vec()
                };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())
                    .unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        server
    }

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sharkstream-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn downloads_and_checks_the_installer() {
        let content = b"un instalador de mentira";
        let folder = empty_folder("actualizar");
        let server = serve(content, sha256(content).to_ascii_uppercase());
        let release = look_up(&server).unwrap().expect("99.0.0 es más nueva");
        assert_eq!(release.version, "99.0.0");
        let mut last = (0, 0);
        let file = download(&server, &release, &folder, |received, total| {
            last = (received, total);
            true
        });
        let file = file.unwrap().unwrap();
        assert_eq!(fs::read(&file).unwrap(), content);
        assert_eq!(last, (content.len() as u64, content.len() as u64));

        // Stopped half way: nothing is left.
        fs::remove_file(&file).unwrap();
        assert_eq!(download(&server, &release, &folder, |received, _| received == 0), Ok(None));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn refuses_an_installer_that_is_not_the_published_one() {
        let folder = empty_folder("actualizar-mal");
        let server = serve(b"otra cosa", sha256(b"el de verdad"));
        let mut release = look_up(&server).unwrap().unwrap();
        assert!(download(&server, &release, &folder, |_, _| true).is_err());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);

        // From another place, or without a fingerprint: it is not even downloaded.
        let good = release.installer.clone().unwrap();
        for bad in [
            Some(Installer { url: "https://example.com/a.exe".into(), ..good.clone() }),
            Some(Installer { sha256: None, ..good.clone() }),
            None,
        ] {
            release.installer = bad;
            assert!(download(&server, &release, &folder, |_, _| panic!("no debe empezar")).is_err());
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_an_installed_copy_updates_itself() {
        let base = empty_folder("instalada");
        let bin = base.join("bin").join("64bit");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(base.join("data").join("libobs")).unwrap();
        let executable = bin.join("SharkStream.exe");
        fs::write(&executable, b"x").unwrap();
        assert!(!installed_copy(&executable), "una copia portable no tiene desinstalador");
        fs::write(base.join("unins000.exe"), b"x").unwrap();
        assert!(installed_copy(&executable));
        let _ = fs::remove_dir_all(&base);
    }
}
