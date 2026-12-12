//! Identify the pinned WPT checkout directly from Git's on-disk metadata.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};

pub const PINNED_WPT_REVISION: &str = "4ab40887a44ed29f22df668549dfa2e4df8a0d33";
pub const NOT_RUN: &str = "not run (LHTML_WPT unset)";

/// Print skipped corpus coverage even when libtest captures a successful test.
pub fn report_unavailable(suite: &str) {
    use std::io::Write;
    let _ = writeln!(io::stderr().lock(), "{suite}: {NOT_RUN}");
}

/// Absence is distinct from an invalid corpus, which must fail the run.
pub fn configured() -> Result<Option<PathBuf>, String> {
    let Some(path) = std::env::var_os("LHTML_WPT").filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let path = PathBuf::from(path);
    verify(&path)?;
    Ok(Some(path))
}

fn optional_file(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn revision(root: &Path) -> Result<(String, Option<String>), String> {
    let dotgit = root.join(".git");
    let read = |p: &Path| fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let git = if dotgit.is_dir() {
        dotgit
    } else {
        let pointer = read(&dotgit)?;
        let path = pointer.trim().strip_prefix("gitdir: ").ok_or("invalid .git file")?;
        root.join(path)
    };
    let common = optional_file(&git.join("commondir"))
        .map_err(|e| e.to_string())?
        .map_or_else(|| git.clone(), |path| git.join(path.trim()));
    let head = read(&git.join("HEAD"))?;
    let rev = if let Some(reference) = head.trim().strip_prefix("ref: ") {
        if !reference.starts_with("refs/")
            || reference.contains('\\')
            || !Path::new(reference)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(format!("invalid HEAD reference {reference}"));
        }
        if let Some(loose) = optional_file(&common.join(reference)).map_err(|e| e.to_string())? {
            loose.trim().to_owned()
        } else {
            read(&common.join("packed-refs"))?
                .lines()
                .filter_map(|row| row.split_once(' '))
                .find_map(|(oid, name)| (name == reference).then(|| oid.to_owned()))
                .ok_or_else(|| format!("{reference} missing from packed-refs"))?
        }
    } else {
        head.trim().to_owned()
    };
    let shallow = optional_file(&common.join("shallow")).map_err(|e| e.to_string())?;
    Ok((rev, shallow))
}

pub fn verify(root: &Path) -> Result<(), String> {
    let (found, shallow) = revision(root)
        .map_err(|why| format!("WPT revision found <unreadable> ({why}), expected {PINNED_WPT_REVISION}"))?;
    if found != PINNED_WPT_REVISION {
        return Err(format!("WPT revision found {found}, expected {PINNED_WPT_REVISION}"));
    }
    // The dispatched shallow corpus is a depth-one checkout. In a full checkout
    // there is no shallow boundary to check.
    if let Some(shallow) = shallow
        && !shallow.lines().any(|oid| oid == found)
    {
        return Err(format!(
            "WPT shallow boundary found {}, expected {PINNED_WPT_REVISION} for the depth-one corpus",
            shallow.trim()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_in_detached_loose_packed_and_linked_worktrees() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/T34-scratch")
            .join(format!(
                "corpus-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        let missing = verify(&root).unwrap_err();
        assert!(missing.contains("<unreadable>") && missing.contains(PINNED_WPT_REVISION));
        let git = root.join(".git");
        fs::create_dir_all(git.join("refs/heads")).unwrap();
        fs::write(git.join("HEAD"), PINNED_WPT_REVISION).unwrap();
        verify(&root).unwrap();
        let wrong = "0000000000000000000000000000000000000001";
        fs::write(git.join("shallow"), wrong).unwrap();
        assert!(verify(&root).unwrap_err().contains(wrong));
        fs::write(git.join("shallow"), PINNED_WPT_REVISION).unwrap();
        fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(git.join("refs/heads/main"), wrong).unwrap();
        let message = verify(&root).unwrap_err();
        assert!(message.contains(wrong) && message.contains(PINNED_WPT_REVISION));
        fs::write(git.join("refs/heads/main"), PINNED_WPT_REVISION).unwrap();
        verify(&root).unwrap();
        fs::remove_file(git.join("refs/heads/main")).unwrap();
        fs::write(
            git.join("packed-refs"),
            format!("{PINNED_WPT_REVISION} refs/heads/main\n"),
        )
        .unwrap();
        verify(&root).unwrap();
        let linked = root.join("linked");
        fs::create_dir(&linked).unwrap();
        fs::create_dir_all(git.join("worktrees/linked")).unwrap();
        fs::write(linked.join(".git"), "gitdir: ../.git/worktrees/linked\n").unwrap();
        fs::write(git.join("worktrees/linked/commondir"), "../..\n").unwrap();
        fs::write(git.join("worktrees/linked/HEAD"), "ref: refs/heads/main\n").unwrap();
        verify(&linked).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
