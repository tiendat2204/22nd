//! Persisted repo registry (`repos.json`). Owned by Track C.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use twenty2nd_client::workspace::{Repo, RepoKind, WorkspaceError};

use crate::cmd;

#[derive(Serialize, Deserialize)]
struct FileRepo {
    name: String,
    root: PathBuf,
    kind: String,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    repos: Vec<FileRepo>,
}

pub struct Registry {
    path: PathBuf,
    repos: Vec<Repo>,
    /// Set when the file existed but could not be read; `save` then refuses so
    /// the real file is never overwritten with an empty registry.
    read_error: Option<String>,
}

fn expand_tilde(p: &Path) -> PathBuf {
    if let Ok(rest) = p.strip_prefix("~") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    p.to_owned()
}

fn name_of(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

impl Registry {
    /// Missing file: empty. Unparsable: moved to `<file>.bad`, empty.
    pub fn load(path: &Path) -> Registry {
        let mut reg = Registry {
            path: path.to_owned(),
            repos: Vec::new(),
            read_error: None,
        };
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    reg.read_error = Some(format!("{}: {e}", path.display()));
                }
                return reg;
            }
        };
        match serde_json::from_slice::<File>(&bytes) {
            Ok(f) => {
                reg.repos = f
                    .repos
                    .into_iter()
                    .map(|r| Repo {
                        name: r.name,
                        root: r.root,
                        kind: if r.kind == "folder" {
                            RepoKind::Folder
                        } else {
                            RepoKind::Git
                        },
                    })
                    .collect();
            }
            Err(_) => {
                let mut bad = path.as_os_str().to_owned();
                bad.push(".bad");
                let _ = fs::rename(path, PathBuf::from(bad));
            }
        }
        reg
    }

    /// Temp file in the same directory, then rename.
    pub fn save(&self) -> io::Result<()> {
        if let Some(e) = &self.read_error {
            return Err(io::Error::other(format!(
                "registry unreadable, not overwriting: {e}"
            )));
        }
        let f = File {
            version: 1,
            repos: self
                .repos
                .iter()
                .map(|r| FileRepo {
                    name: r.name.clone(),
                    root: r.root.clone(),
                    kind: match r.kind {
                        RepoKind::Git => "git",
                        RepoKind::Folder => "folder",
                    }
                    .to_owned(),
                })
                .collect(),
        };
        let json = serde_json::to_vec_pretty(&f).map_err(io::Error::other)?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut tmp = self.path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &self.path)
    }

    pub fn add(&mut self, path: &Path) -> Result<Repo, WorkspaceError> {
        let expanded = expand_tilde(path);
        let canon =
            fs::canonicalize(&expanded).map_err(|_| WorkspaceError::NotFound(path.to_owned()))?;
        let dir = if canon.is_dir() {
            canon.clone()
        } else {
            canon.parent().map(Path::to_owned).unwrap_or(canon.clone())
        };

        let (root, kind) = Self::resolve(&dir)?;
        if let Some(existing) = self.repos.iter().find(|r| r.root == root) {
            return Ok(existing.clone());
        }
        let repo = Repo {
            name: name_of(&root),
            root,
            kind,
        };
        self.repos.push(repo.clone());
        Ok(repo)
    }

    fn resolve(dir: &Path) -> Result<(PathBuf, RepoKind), WorkspaceError> {
        let bare = cmd::run(dir, &["rev-parse", "--is-bare-repository"]);
        let Ok(bare) = bare else {
            return Ok((dir.to_owned(), RepoKind::Folder));
        };
        if bare.trim() == "true" {
            return Err(WorkspaceError::BareRepo(dir.to_owned()));
        }
        let inside = cmd::run(dir, &["rev-parse", "--is-inside-work-tree"])?;
        if inside.trim() != "true" {
            return Ok((dir.to_owned(), RepoKind::Folder));
        }
        let common = cmd::run(
            dir,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let common = fs::canonicalize(common.trim_end_matches('\n'))?;
        let root = if common.file_name().is_some_and(|n| n == ".git") {
            common.parent().map(Path::to_owned)
        } else {
            None
        };
        let root = match root {
            Some(r) => r,
            // Submodules and other layouts: fall back to the current toplevel.
            None => {
                let top = cmd::run(dir, &["rev-parse", "--show-toplevel"])?;
                fs::canonicalize(top.trim_end_matches('\n'))?
            }
        };
        Ok((root, RepoKind::Git))
    }

    pub fn remove(&mut self, root: &Path) -> Result<(), WorkspaceError> {
        let before = self.repos.len();
        self.repos.retain(|r| r.root != root);
        if self.repos.len() == before {
            return Err(WorkspaceError::NotFound(root.to_owned()));
        }
        Ok(())
    }

    pub fn repos(&self) -> &[Repo] {
        &self.repos
    }
}
