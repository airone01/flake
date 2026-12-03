use anyhow::{Context as _, Result};
use git2::{Oid, Repository};
use log::trace;
use std::path::{Path, PathBuf};
use tempdir::TempDir;

/// Resolves a ref to a commit in the source repo, so branch names that
/// aren't checked out (e.g. `main`) work too.
pub fn resolve(repo_dir: &Path, r#ref: &str) -> Result<Oid> {
    let repo = Repository::open(repo_dir)
        .with_context(|| format!("Failed to open repo at '{}'", repo_dir.display()))?;
    let commit = repo
        .revparse_single(r#ref)
        .and_then(|obj| obj.peel_to_commit())
        .with_context(|| format!("Failed to resolve ref '{}'", r#ref))?;
    trace!("Resolved '{}' to {}", r#ref, commit.id());
    Ok(commit.id())
}

pub fn checkout(repo_dir: &Path, oid: Oid) -> Result<(PathBuf, TempDir)> {
    let tmpdir = TempDir::new("lstr").context("Failed create temporary directory")?;
    let mut tmp_path = tmpdir.path().to_path_buf();
    if tmp_path.is_symlink() {
        tmp_path = tmp_path.read_link().context("Failed to read temp link")?;
    }

    let repo_dir = repo_dir.to_str().unwrap();
    trace!("Cloning '{}' to '{}'", repo_dir, tmp_path.to_str().unwrap());
    let repo = Repository::clone(repo_dir, &tmp_path)?;
    let commit = repo
        .find_commit(oid)
        .with_context(|| format!("Commit {oid} is not reachable from any ref in the clone"))?;

    trace!("Checking out {} at '{}'", oid, tmp_path.to_str().unwrap());
    repo.checkout_tree(commit.as_object(), None)
        .context("Failed to checkout")?;
    repo.set_head_detached(oid).context("Failed to set HEAD")?;

    Ok((tmp_path, tmpdir))
}
