//! Git utility functions.

use git2::{Repository, ObjectType};
use std::path::Path;

/// Get the current HEAD commit SHA from a repository
pub fn get_head_sha(repo_path: &Path) -> Option<String> {
    let repo = Repository::open(repo_path).ok()?;
    let head = repo.head().ok()?;
    let oid = head.peel(ObjectType::Commit).ok()?;
    Some(oid.to_string())
}

/// Get all branches in a repository
pub fn get_branches(repo_path: &Path) -> Result<Vec<String>, git2::Error> {
    let repo = Repository::open(repo_path)?;
    let mut branches = Vec::new();

    for branch in repo.branches(None)? {
        let (branch, _) = branch?;
        if let Some(name) = branch.name()? {
            branches.push(name.to_string());
        }
    }

    Ok(branches)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_head_sha() {
        // Requires a real git repository to test against
    }
}
