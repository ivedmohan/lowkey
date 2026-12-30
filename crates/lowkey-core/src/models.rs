//! Where model files live on disk, and how they get there (download, verify, unzip).
use crate::catalog::Catalog;
use anyhow::{Context, Result, anyhow, bail};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct DownloadProgress {
    pub file: String,
    pub received: u64,
    pub total: u64,
    /// "downloading" | "verifying" | "unpacking" | "done"
    pub stage: &'static str,
}

#[derive(Debug, Clone)]
pub struct ModelDir {
    pub root: PathBuf,
}

impl ModelDir {
    /// `<data dir>/lowkey/models`, e.g. ~/Library/Application Support/lowkey/models on macOS.
    pub fn default_dir() -> Result<ModelDir> {
        let base = dirs::data_dir().ok_or_else(|| anyhow!("no data dir on this OS"))?;
        Ok(ModelDir { root: base.join("lowkey").join("models") })
    }

    pub fn at(root: impl Into<PathBuf>) -> ModelDir {
        ModelDir { root: root.into() }
    }

    /// Unpacked path for a catalog file name: "en-ru-uk.tzf.gz" -> <root>/en-ru-uk.tzf
    pub fn path_for(&self, file: &str) -> PathBuf {
        self.root.join(file.strip_suffix(".gz").unwrap_or(file))
    }

    /// A file counts as installed when the unpacked file and its sha marker (sha of the download) both exist.
    pub fn is_installed(&self, file: &str, sha256: &str) -> bool {
        let p = self.path_for(file);
        let marker = fs::read_to_string(p.with_extension(ext_plus(&p, "sha256"))).unwrap_or_default();
        p.is_file() && marker.trim() == sha256
    }

    pub fn vad_path(&self) -> PathBuf {
        self.path_for("silero_vad.onnx.gz")
    }

    pub fn pack_path(&self, pack_id: &str) -> PathBuf {
        self.root.join(format!("{pack_id}.tzf"))
    }

    pub fn installed_packs(&self, catalog: &Catalog) -> Vec<String> {
        catalog.packs.iter().filter(|p| self.is_installed(&p.file, &p.sha256)).map(|p| p.id.clone()).collect()
    }

    /// Download `file` from the catalog source, verify its sha256, gunzip it into place.
    /// `progress` is called often; it may be called from this thread only.
    pub fn install(&self, catalog: &Catalog, file: &str, sha256: &str, total: u64, mut progress: impl FnMut(DownloadProgress)) -> Result<PathBuf> {
        fs::create_dir_all(&self.root).with_context(|| format!("create {}", self.root.display()))?;
        let dest = self.path_for(file);
        if self.is_installed(file, sha256) {
            progress(DownloadProgress { file: file.into(), received: total, total, stage: "done" });
            return Ok(dest);
        }
        let url = catalog.download_url(file);
        let part = self.root.join(format!("{file}.part"));
        let mut out = fs::File::create(&part).with_context(|| format!("create {}", part.display()))?;
        let resp = ureq::get(&url).call().with_context(|| format!("GET {url}"))?;
        let total = resp.header("content-length").and_then(|v| v.parse().ok()).unwrap_or(total);
        let mut reader = resp.into_reader();
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        let mut received = 0u64;
        loop {
            let n = reader.read(&mut buf).context("read body")?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n]).context("write .part")?;
            received += n as u64;
            progress(DownloadProgress { file: file.into(), received, total, stage: "downloading" });
        }
        drop(out);
        progress(DownloadProgress { file: file.into(), received, total, stage: "verifying" });
        let got = format!("{:x}", hasher.finalize());
        if got != sha256 {
            let _ = fs::remove_file(&part);
            bail!("{file}: sha256 mismatch (expected {sha256}, got {got})");
        }
        progress(DownloadProgress { file: file.into(), received, total, stage: "unpacking" });
        gunzip(&part, &dest)?;
        fs::write(dest.with_extension(ext_plus(&dest, "sha256")), sha256).context("write sha marker")?;
        let _ = fs::remove_file(&part);
        progress(DownloadProgress { file: file.into(), received, total, stage: "done" });
        Ok(dest)
    }

    /// Install the VAD (needed for every session) and one pack.
    pub fn install_pack(&self, catalog: &Catalog, pack_id: &str, mut progress: impl FnMut(DownloadProgress)) -> Result<()> {
        let vad = catalog.aux("silero_vad.onnx.gz").ok_or_else(|| anyhow!("catalog has no VAD entry"))?;
        self.install(catalog, &vad.file, &vad.sha256, vad.size, &mut progress)?;
        let pack = catalog.pack(pack_id).ok_or_else(|| anyhow!("unknown pack {pack_id}"))?;
        self.install(catalog, &pack.file, &pack.sha256, pack.size, &mut progress)?;
        Ok(())
    }

    pub fn remove_pack(&self, pack_id: &str) -> Result<()> {
        let p = self.pack_path(pack_id);
        let _ = fs::remove_file(p.with_extension(ext_plus(&p, "sha256")));
        if p.exists() {
            fs::remove_file(&p)?;
        }
        Ok(())
    }
}

/// "model.tzf" + "sha256" -> extension "tzf.sha256", so the marker sits next to the file.
fn ext_plus(p: &Path, add: &str) -> String {
    match p.extension().and_then(|e| e.to_str()) {
        Some(e) => format!("{e}.{add}"),
        None => add.to_string(),
    }
}

fn gunzip(src: &Path, dest: &Path) -> Result<()> {
    let f = fs::File::open(src)?;
    let mut gz = flate2::read::GzDecoder::new(std::io::BufReader::new(f));
    let tmp = dest.with_extension(ext_plus(dest, "tmp"));
    let mut out = std::io::BufWriter::new(fs::File::create(&tmp)?);
    std::io::copy(&mut gz, &mut out).with_context(|| format!("gunzip {}", src.display()))?;
    out.flush()?;
    drop(out);
    fs::rename(&tmp, dest)?;
    Ok(())
}
