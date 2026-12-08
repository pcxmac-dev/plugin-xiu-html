use std::fs::File;
use std::io;
use std::path::Path;

use super::LocalFileProvider;

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "link outside the root or path changed during open",
    )
}

impl LocalFileProvider {
    #[cfg(unix)]
    pub(super) fn open_file(&self, path: &Path) -> io::Result<File> {
        // Allow an existing link to a regular file within the root. Walk the checked
        // result without following further links, including if a directory was replaced.
        let canonical = path.canonicalize()?;
        let relative = canonical.strip_prefix(&self.root).map_err(|_| denied())?;
        self.open_relative(relative)
    }

    #[cfg(unix)]
    fn open_relative(&self, relative: &Path) -> io::Result<File> {
        use rustix::fs::{Mode, OFlags, openat};
        let mut directory = self.directory.try_clone()?;
        let mut names = relative.iter().peekable();
        while let Some(name) = names.next() {
            let mut flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
            if names.peek().is_some() {
                flags |= OFlags::DIRECTORY;
            }
            directory = openat(&directory, name, flags, Mode::empty())?.into();
        }
        Ok(directory)
    }

    #[cfg(windows)]
    pub(super) fn open_file(&self, path: &Path) -> io::Result<File> {
        // path_for already checked the prefix (case-insensitive on Windows). Rebuild
        // from the trusted root spelling, including on a case-sensitive directory.
        let relative = path
            .components()
            .skip(self.root_text.components().count())
            .collect::<std::path::PathBuf>();
        self.open_relative(&relative, 0)
    }

    #[cfg(windows)]
    fn open_relative(&self, relative: &Path, links: usize) -> io::Result<File> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        // Keep each ancestor open without write/delete sharing while opening its child.
        // BACKUP_SEMANTICS opens directories. OPEN_REPARSE_POINT opens a link itself.
        let path = self.root.join(relative);
        let mut handles = Vec::new();
        for part in path
            .ancestors()
            .take_while(|part| part.starts_with(&self.root))
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            let file = File::options()
                .access_mode(0x80 | if part == path { 1 } else { 0 }) // READ_ATTRIBUTES / READ_DATA
                .share_mode(1)
                .custom_flags(0x02000000 | 0x00200000)
                .open(part)?;
            if file.metadata()?.file_attributes() & 0x400 != 0 {
                if links >= 32 {
                    return Err(denied());
                }
                // Inspect the link itself while its handle prevents replacement. Check
                // its target before opening anything there (a junction may name a share).
                let target = std::fs::read_link(part)?;
                let resolved = if target.is_absolute() {
                    super::local_paths::plain_root(&target).ok_or_else(denied)?
                } else {
                    let parent = part
                        .parent()
                        .and_then(super::local_paths::plain_root)
                        .ok_or_else(denied)?;
                    parent.join(target)
                };
                let tail = path.strip_prefix(part).map_err(|_| denied())?;
                let resolved = resolved.join(tail);
                super::check_local_path(&resolved).map_err(|_| denied())?;
                if !super::local_paths::starts_with_text(&resolved, &self.root_text) {
                    return Err(denied());
                }
                let inside = resolved
                    .components()
                    .skip(self.root_text.components().count())
                    .collect::<std::path::PathBuf>();
                return self.open_relative(&inside, links + 1);
            }
            handles.push(file);
        }
        handles.pop().ok_or_else(denied)
    }
}
