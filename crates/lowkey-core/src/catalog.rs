//! The list of TinyASR language packs, generated from the Hugging Face file tree (see catalog.json).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Language {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pack {
    /// e.g. "en-ru-uk"; also the stem of the model file.
    pub id: String,
    /// e.g. "en-ru-uk.tzf.gz" on Hugging Face.
    pub file: String,
    pub languages: Vec<Language>,
    /// Size of the gzipped download in bytes.
    pub size: u64,
    /// SHA-256 of the gzipped download.
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Aux {
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub source: String,
    pub revision: String,
    pub fetched_at: String,
    pub packs: Vec<Pack>,
    pub aux: Vec<Aux>,
}

const CATALOG_JSON: &str = include_str!("../catalog.json");

impl Catalog {
    pub fn builtin() -> Catalog {
        serde_json::from_str(CATALOG_JSON).expect("catalog.json is valid")
    }

    pub fn pack(&self, id: &str) -> Option<&Pack> {
        self.packs.iter().find(|p| p.id == id)
    }

    /// The first pack that contains a language code ("hi" -> hi-mr-ur). Several packs may contain the same
    /// language (English is in four); prefer `packs_for_language` plus what is installed when that matters.
    pub fn pack_for_language(&self, code: &str) -> Option<&Pack> {
        self.packs_for_language(code).into_iter().next()
    }

    /// Every pack that contains the language, packs that list it first before the others.
    pub fn packs_for_language(&self, code: &str) -> Vec<&Pack> {
        let mut v: Vec<&Pack> = self.packs.iter().filter(|p| p.languages.iter().any(|l| l.code == code)).collect();
        v.sort_by_key(|p| if p.languages.first().map(|l| l.code == code).unwrap_or(false) { 0 } else { 1 });
        v
    }

    /// Pick the pack to use for a language: an installed one if any, else the first candidate.
    pub fn pick_pack<'a>(&'a self, code: &str, installed: &[String]) -> Option<&'a Pack> {
        let c = self.packs_for_language(code);
        c.iter().find(|p| installed.contains(&p.id)).copied().or_else(|| c.first().copied())
    }

    pub fn aux(&self, file: &str) -> Option<&Aux> {
        self.aux.iter().find(|a| a.file == file)
    }

    /// Every language across all packs, sorted by name, with the pack that provides it.
    pub fn languages(&self) -> Vec<(Language, String)> {
        let mut v: Vec<(Language, String)> = self
            .packs
            .iter()
            .flat_map(|p| p.languages.iter().cloned().map(move |l| (l, p.id.clone())))
            .collect();
        v.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        v
    }

    pub fn download_url(&self, file: &str) -> String {
        format!("{}/resolve/{}/models/{}", self.source, self.revision, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_parses_and_has_english() {
        let c = Catalog::builtin();
        assert!(c.packs.len() >= 38);
        assert_eq!(c.pack_for_language("en").unwrap().id, "en-es-it-pt");
        assert_eq!(c.pick_pack("en", &["en-ru-uk".to_string()]).unwrap().id, "en-ru-uk");
        assert_eq!(c.pick_pack("hi", &[]).unwrap().id, "hi-mr-ur");
        assert!(c.aux("silero_vad.onnx.gz").is_some());
        assert!(c.download_url("x.tzf.gz").ends_with("/models/x.tzf.gz"));
    }
}
