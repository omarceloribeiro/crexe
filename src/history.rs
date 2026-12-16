//! Per-document lineage points only to immutable, approved source snapshots.
use crate::{cache, paths, project::Project, GeneratedFile};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_yaml::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub(crate) const METADATA: &str = "CREXE-GENERATION.json";

pub(crate) struct History {
    root: PathBuf,
    index: PathBuf,
    legacy: PathBuf,
    origin: String,
    content: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pointer {
    schema: u32,
    revision: String,
    metadata_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    content: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Metadata {
    schema: u32,
    pub request: String,
    pub parent: Option<String>,
    pub prompt: String,
    pub spec: Value,
    pub profile: String,
    pub parameters: serde_json::Value,
    pub change_kind: Option<String>,
    pub reason: Option<String>,
    pub sources: BTreeMap<String, String>,
}

pub(crate) struct Baseline {
    pub revision: PathBuf,
    pub metadata: Metadata,
}

fn normalized(text: &str) -> String {
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.to_owned()
    }
}

pub(crate) fn document_key(document: &Path) -> Result<String> {
    let path = document.canonicalize()?;
    let key = if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("crexe"))
    {
        format!(
            "name:{}",
            normalized(
                path.file_name()
                    .and_then(|s| s.to_str())
                    .context("Nome .crexe inválido")?
            )
        )
    } else {
        normalized(&path.to_string_lossy())
    };
    Ok(digest(
        format!("{}:{}:{key}", std::env::consts::OS, std::env::consts::ARCH).as_bytes(),
    ))
}

impl History {
    pub fn new(root: &Path, document: &Path) -> Result<Self> {
        let content = if document
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("crexe"))
        {
            Some(crate::cache::hash(document)?)
        } else {
            None
        };
        Self::for_document(root, document, content)
    }

    pub fn for_document(root: &Path, document: &Path, content: Option<String>) -> Result<Self> {
        let path = normalized(&document.canonicalize()?.to_string_lossy());
        let origin = digest(
            format!("{}:{}:{path}", std::env::consts::OS, std::env::consts::ARCH).as_bytes(),
        );
        let dir = root.join(".documents");
        let legacy = dir.join(format!("{origin}.json"));
        let index = if content.is_some() {
            dir.join(format!("name-{}.json", document_key(document)?))
        } else {
            legacy.clone()
        };
        Ok(Self {
            root: root.into(),
            index,
            legacy,
            origin,
            content,
        })
    }

    pub fn id(&self) -> &str {
        self.index.file_stem().unwrap().to_str().unwrap()
    }

    fn pointer(&self, index: &Path) -> Result<Option<Pointer>> {
        paths::reject_links(index)?;
        if !index.try_exists()? {
            return Ok(None);
        }
        let pointer: Pointer = serde_json::from_slice(&bounded_read(index, 4096)?)?;
        if pointer.schema != 1 {
            bail!("Unsupported document history");
        }
        Ok(Some(pointer))
    }

    pub fn conflict(&self) -> Result<bool> {
        Ok(self.pointer(&self.index)?.is_some_and(|p| {
            p.origin.as_ref().is_some_and(|o| o != &self.origin) && p.content != self.content
        }))
    }

    pub fn load(&self) -> Result<Option<Baseline>> {
        let pointer = match self.pointer(&self.index)? {
            Some(p) => Some(p),
            None if self.index != self.legacy => self.pointer(&self.legacy)?,
            None => None,
        };
        pointer.map(|p| self.read_revision(&p)).transpose()
    }

    // Only plaintext has a filename-derived display name that proves which
    // name an old, irreversible path hash represented. Never guess for YAML.
    pub fn migrate(&self, plaintext_request: Option<&str>) -> Result<Option<Baseline>> {
        let mut base = self.load()?;
        if self.index == self.legacy || self.index.try_exists()? {
            return Ok(base);
        }
        if let Some(request) = plaintext_request.filter(|_| base.is_none()) {
            let directory = self.index.parent().unwrap();
            if directory.try_exists()? {
                for entry in fs::read_dir(directory)? {
                    let index = entry?.path();
                    let id = index
                        .file_stem()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    if id.len() != 64
                        || !id.bytes().all(|c| c.is_ascii_hexdigit())
                        || index.extension().is_none_or(|e| e != "json")
                    {
                        continue;
                    }
                    let Ok(Some(pointer)) = self.pointer(&index) else {
                        continue;
                    };
                    let Ok(candidate) = self.read_revision(&pointer) else {
                        continue;
                    };
                    if candidate.metadata.request != request || !candidate.cached() {
                        continue;
                    }
                    if base.is_some() {
                        bail!("Vários caches antigos equivalentes. Abra o arquivo na pasta original ou use --fresh. Nenhum cache foi removido.");
                    }
                    base = Some(candidate);
                }
            }
        }
        if let Some(b) = &base {
            self.publish(&b.revision)?;
        }
        Ok(base)
    }

    fn read_revision(&self, pointer: &Pointer) -> Result<Baseline> {
        let relative = paths::relative_file(&pointer.revision)?;
        if relative.components().count() != 2 {
            bail!("Invalid history revision");
        }
        let revision = self.root.join(relative);
        let metadata_path = revision.join(METADATA);
        paths::reject_links(&metadata_path)?;
        let bytes = bounded_read(&metadata_path, 2 * 1024 * 1024)?;
        if digest(&bytes) != pointer.metadata_hash {
            bail!("Baseline metadata missing or modified; use --fresh to start without it");
        }
        let metadata: Metadata = serde_json::from_slice(&bytes)?;
        if metadata.schema != 1 || metadata.sources.is_empty() || metadata.sources.len() > 134 {
            bail!("Invalid baseline source inventory");
        }
        let baseline = Baseline { revision, metadata };
        // Validate only source files, independently of compiled artifacts.
        baseline.files()?;
        Ok(baseline)
    }

    pub fn publish(&self, revision: &Path) -> Result<()> {
        let relative = revision
            .strip_prefix(&self.root)?
            .to_string_lossy()
            .replace('\\', "/");
        let pointer = Pointer {
            schema: 1,
            origin: self.content.as_ref().map(|_| self.origin.clone()),
            content: self.content.clone(),
            revision: relative,
            metadata_hash: cache::hash(&revision.join(METADATA))?,
        };
        paths::reject_links(&self.index)?;
        let parent = self.index.parent().context("Invalid history directory")?;
        fs::create_dir_all(parent)?;
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        staged.write_all(&serde_json::to_vec_pretty(&pointer)?)?;
        staged.as_file().sync_all()?;
        staged.persist(&self.index).map_err(|e| e.error)?;
        Ok(())
    }
}

impl Baseline {
    pub fn id(&self) -> String {
        format!(
            "{}/{}",
            self.revision
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy(),
            self.revision.file_name().unwrap().to_string_lossy()
        )
    }
    pub fn files(&self) -> Result<Vec<GeneratedFile>> {
        let mut files = Vec::new();
        let mut total = 0;
        for (relative, hash) in &self.metadata.sources {
            let path = self.revision.join(paths::relative_file(relative)?);
            paths::reject_links(&path)?;
            let bytes = bounded_read(&path, 4 * 1024 * 1024)?;
            total += bytes.len();
            if total > 16 * 1024 * 1024 || digest(&bytes) != *hash {
                bail!("Baseline source missing, modified or too large; use --fresh to start without it");
            }
            if relative != crate::project::MANIFEST {
                files.push(GeneratedFile {
                    path: relative.clone(),
                    content: String::from_utf8(bytes).context("Baseline source must be UTF-8")?,
                });
            }
        }
        Ok(files)
    }
    pub fn cached(&self) -> bool {
        let entry = cache::Entry {
            root: self.revision.parent().unwrap().into(),
            fingerprint: self
                .revision
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        };
        entry.current().as_ref() == Some(&self.revision)
    }
}

impl Metadata {
    pub fn new(
        request: String,
        parent: Option<String>,
        prompt: String,
        spec: Value,
        parameters: serde_json::Value,
    ) -> Self {
        Self {
            schema: 1,
            request,
            parent,
            prompt,
            spec,
            profile: String::new(),
            parameters,
            change_kind: None,
            reason: None,
            sources: BTreeMap::new(),
        }
    }
    pub fn write(&mut self, root: &Path) -> Result<()> {
        let project = Project::load(root)?;
        self.profile = project.profile;
        self.sources.clear();
        let mut total = 0;
        for source in project
            .sources
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(crate::project::MANIFEST))
        {
            if excluded(source) {
                bail!("Compiled or temporary file in source inventory: {source}");
            }
            let path = root.join(paths::relative_file(source)?);
            paths::reject_links(&path)?;
            let bytes = bounded_read(&path, 4 * 1024 * 1024)?;
            total += bytes.len();
            if total > 16 * 1024 * 1024 {
                bail!("Baseline source inventory exceeds 16 MiB");
            }
            std::str::from_utf8(&bytes).context("Baseline sources must use UTF-8")?;
            self.sources.insert(source.to_owned(), digest(&bytes));
        }
        fs::write(root.join(METADATA), serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

fn excluded(path: &str) -> bool {
    let path = path.replace('\\', "/").to_lowercase();
    path.split('/').any(|part| {
        matches!(
            part,
            "bin" | "obj" | "build" | "target" | "node_modules" | ".git"
        )
    }) || [
        "exe", "dll", "pdb", "o", "obj", "so", "dylib", "a", "lib", "zip", "log", "tmp",
    ]
    .contains(&path.rsplit('.').next().unwrap_or(""))
}

fn bounded_read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        bail!("Expected a regular source file");
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        bail!("Baseline file exceeds limit");
    }
    Ok(bytes)
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_keeps_path_index_and_does_not_guess_between_old_copies() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let document = root.join("ação.crexe");
        fs::write(&document, "sample").unwrap();
        let old = History::for_document(root, &document, None).unwrap();
        let entry = cache::Entry {
            root: root.join("old"),
            fingerprint: "old".into(),
        };
        let _lock = entry.lock().unwrap();
        let workspace = tempfile::tempdir().unwrap();
        fs::write(workspace.path().join("source"), "ok").unwrap();
        let mut metadata = Metadata::new(
            "v1".into(),
            None,
            "sample".into(),
            Value::Null,
            serde_json::Value::Null,
        );
        metadata.sources.insert("source".into(), digest(b"ok"));
        fs::write(
            workspace.path().join(METADATA),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();
        let rev = entry.publish(workspace.path()).unwrap();
        old.publish(&rev).unwrap();
        let copy = root.join("outro/ação.crexe");
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::copy(&document, &copy).unwrap();
        let history = History::new(root, &copy).unwrap();
        assert_ne!(old.id(), history.id());
        let folder = |file: &Path| {
            crate::installation::folder(&crate::Commands::OpenCache {
                file: file.into(),
                cache_dir: Some(root.into()),
            })
        };
        assert!(folder(&copy).is_err());
        assert_eq!(folder(&document).unwrap(), rev);
        let second = root
            .join(".documents")
            .join(format!("{}.json", "e".repeat(64)));
        fs::copy(&old.index, &second).unwrap();
        assert!(history.migrate(Some("v1")).is_err());
        assert!(!history.index.exists());
        assert!(second.is_file());
        fs::remove_file(second).unwrap();
        let accepted = history.migrate(Some("v1")).unwrap().unwrap();
        assert_eq!(accepted.revision, rev);
        assert!(old.index.is_file());
        assert!(history.index.is_file());
        assert_eq!(history.id(), History::new(root, &document).unwrap().id());
        assert!(!History::new(root, &document).unwrap().conflict().unwrap());
        fs::write(&document, "different").unwrap();
        assert!(History::new(root, &document).unwrap().conflict().unwrap());
        assert!(folder(&document).is_err());
        assert_eq!(folder(&copy).unwrap(), rev);
        fs::write(&copy, "local edit").unwrap();
        assert_eq!(folder(&copy).unwrap(), rev);
    }
}
