use std::fs;
use std::path::{Path, PathBuf};

use sheetwrite_document::{Problem, ProblemCode};

use crate::report::{ExitStatus, Failure};

/// The folders an agent may use, with every link in their names followed.
#[derive(Debug)]
pub(super) struct Folders(Vec<PathBuf>);

/// A file in one of the folders. Its name is relative to the folder, which keeps answers short and
/// tells the agent nothing about the rest of the machine.
#[derive(Debug)]
pub(super) struct FileInFolder {
    pub(super) folder: PathBuf,
    pub(super) name: PathBuf,
}

impl Folders {
    pub(super) fn open(asked: &[PathBuf]) -> Result<Self, Failure> {
        let mut folders = Vec::with_capacity(asked.len());
        for path in asked {
            let found = fs::canonicalize(path).ok().filter(|folder| folder.is_dir());
            let folder = found.ok_or_else(|| {
                let message = format!("{} is no folder that can be opened.", path.display());
                let problem = Problem::new(ProblemCode::FileAccess, message);
                Failure::new(ExitStatus::FileFailed, vec![problem])
            })?;
            folders.push(folder);
        }

        Ok(Self(folders))
    }

    /// A file that exists. Links are followed first, so none can lead out of the folders.
    pub(super) fn existing(&self, asked: &str) -> Result<FileInFolder, Problem> {
        let mut tried = self.0.iter().map(|folder| folder.join(asked));
        let found = tried.find_map(|path| fs::canonicalize(path).ok());
        let path = found.ok_or_else(|| {
            let message = format!("There is no file {asked} in the allowed folders.");
            Problem::new(ProblemCode::FileAccess, message)
                .with_hint("Give its name relative to an allowed folder.")
        })?;

        self.locate(&path).ok_or_else(|| outside(asked))
    }

    /// A file to be created. Its folder has to exist.
    pub(super) fn new_file(&self, asked: &str) -> Result<FileInFolder, Problem> {
        let first = self.0.first().ok_or_else(|| outside(asked))?;
        let path = first.join(asked);
        let parent = path
            .parent()
            .and_then(|folder| fs::canonicalize(folder).ok());

        let (Some(folder), Some(name)) = (parent, path.file_name()) else {
            let message = format!("The folder of {asked} doesn't exist.");
            return Err(Problem::new(ProblemCode::FileAccess, message));
        };
        self.locate(&folder.join(name))
            .ok_or_else(|| outside(asked))
    }

    fn locate(&self, path: &Path) -> Option<FileInFolder> {
        self.0.iter().find_map(|folder| {
            let name = path.strip_prefix(folder).ok()?;
            Some(FileInFolder {
                folder: folder.clone(),
                name: name.to_owned(),
            })
        })
    }
}

impl FileInFolder {
    pub(super) fn path(&self) -> PathBuf {
        self.folder.join(&self.name)
    }
}

fn outside(asked: &str) -> Problem {
    let message = format!("{asked} is outside the allowed folders.");
    let hint = "Use a file in an allowed folder, or ask the user to allow another one.";
    Problem::new(ProblemCode::FileAccess, message).with_hint(hint)
}
