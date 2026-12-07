//! The directory picker's reads: the folders of a folder, listed off the input thread.
//!
//! Each read runs on a short-lived thread of its own, at most [`MAX_READS`] at a time, so a
//! folder on a mount that hangs holds back only its own column; the others wait in a queue.
//! Answers come back through a channel to the client's loop, which hands them to
//! [`crate::app::App::on_listing`], as the file checks of [`crate::detect`] do.

use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Reads that run at once.
pub(crate) const MAX_READS: usize = 4;
/// The folders a listing holds at most, of those shown with hidden folders left out and of
/// those shown with them.
pub(crate) const MAX_FOLDERS: usize = 2000;

/// A folder of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Folder {
    pub name: OsString,
    /// The name as it is shown: lossy for a name that is not UTF-8, control characters as `?`.
    pub label: String,
    /// It holds an entry named `.git`.
    pub git: bool,
}

impl Folder {
    pub(crate) fn new(name: OsString, git: bool) -> Self {
        let label = name
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_control() { '?' } else { c })
            .collect();
        Self { name, label, git }
    }

    /// Its name starts with `.`.
    pub(crate) fn hidden(&self) -> bool {
        self.label.starts_with('.')
    }
}

/// The folders of a folder, sorted by name ignoring case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Folders {
    pub folders: Vec<Folder>,
    /// There were more folders than [`MAX_FOLDERS`] whose names do not start with `.`.
    pub cut_shown: bool,
    /// There were more folders than [`MAX_FOLDERS`] in all.
    pub cut_all: bool,
}

/// The answer to a read: the folder read and its folders, or `Err` when it cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listing {
    pub path: PathBuf,
    pub result: Result<Folders, ()>,
    /// The read is over: no other answer for this folder follows. A first answer that is not
    /// the last is replaced by the next one.
    pub last: bool,
}

/// Where a read sends its answers: each listing, and whether it is the last.
pub(crate) type Sink<'a> = &'a dyn Fn(Result<Folders, ()>, bool);

/// What lists a folder, on a read's thread: the folder, the name to keep past the cut, and
/// where to send each answer.
pub(crate) type Lister = Arc<dyn Fn(&Path, Option<&OsStr>, Sink<'_>) + Send + Sync>;

/// The order of a listing: by name ignoring case, then by name.
fn order(a: &Folder, b: &Folder) -> std::cmp::Ordering {
    a.label
        .to_lowercase()
        .cmp(&b.label.to_lowercase())
        .then_with(|| a.name.cmp(&b.name))
}

/// Sorts `folders` and keeps the first [`MAX_FOLDERS`] of those whose names do not start with
/// `.` and the first of all of them, and `keep` wherever it is.
pub(crate) fn sort_and_cut(mut folders: Vec<Folder>, keep: Option<&OsStr>) -> Folders {
    folders.sort_by(order);
    let (mut shown, mut all) = (0, 0);
    let (mut cut_shown, mut cut_all) = (false, false);
    folders.retain(|f| {
        let hidden = f.hidden();
        let in_shown = !hidden && shown < MAX_FOLDERS;
        let in_all = all < MAX_FOLDERS;
        if !hidden {
            shown += 1;
            cut_shown |= shown > MAX_FOLDERS;
        }
        all += 1;
        cut_all |= all > MAX_FOLDERS;
        in_shown || in_all || keep.is_some_and(|k| k == f.name)
    });
    Folders {
        folders,
        cut_shown,
        cut_all,
    }
}

/// The folders of `path`, in two answers. The first comes from the directory's entries alone
/// (`file_type`, which follows nothing): its real folders, and `keep` when it is a symbolic
/// link (the folder a column marks is one), with no git marks. Then the symbolic links are
/// followed and each kept folder is asked whether it holds a `.git`, and the second answer,
/// the last, replaces the first. A link or a folder on a mount that hangs holds back only the
/// second answer: the column is listed meanwhile. When nothing is left for the second step
/// (no folder, no link), the first answer is the last. A folder that cannot be read is one
/// `Err`, the last.
pub(crate) fn list(path: &Path, keep: Option<&OsStr>, send: Sink<'_>) {
    let Ok(entries) = std::fs::read_dir(path) else {
        send(Err(()), true);
        return;
    };
    let (mut folders, mut links) = (Vec::new(), Vec::new());
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            folders.push(Folder::new(entry.file_name(), false));
        } else if kind.is_symlink() {
            links.push(entry.file_name());
        }
    }
    let kept_link = links
        .iter()
        .find(|name| keep.is_some_and(|k| k == name.as_os_str()))
        .cloned();
    let mut first = folders.clone();
    first.extend(kept_link.map(|name| Folder::new(name, false)));
    let first = sort_and_cut(first, keep);
    if first.folders.is_empty() && links.is_empty() {
        send(Ok(first), true);
        return;
    }
    // A folder that holds only links has no first answer: `no folders` would be wrong, and
    // its column stays on `loading…` until the last one.
    if !first.folders.is_empty() {
        send(Ok(first), false);
    }
    for name in links {
        if std::fs::metadata(path.join(&name)).is_ok_and(|m| m.is_dir()) {
            folders.push(Folder::new(name, false));
        }
    }
    let mut out = sort_and_cut(folders, keep);
    for folder in &mut out.folders {
        folder.git = std::fs::symlink_metadata(path.join(&folder.name).join(".git")).is_ok();
    }
    send(Ok(out), true);
}

/// A read's way back to the loop. When it goes away without the last answer sent (the
/// lister panicked, or returned without one), it sends `Err` as the last answer, so the
/// read's place is always freed.
pub(crate) struct LastAnswer {
    pub tx: tokio::sync::mpsc::UnboundedSender<Listing>,
    pub path: PathBuf,
    pub sent: std::cell::Cell<bool>,
}

impl LastAnswer {
    pub(crate) fn send(&self, result: Result<Folders, ()>, last: bool) {
        if self.sent.get() {
            return;
        }
        self.sent.set(last);
        let _ = self.tx.send(Listing {
            path: self.path.clone(),
            result,
            last,
        });
    }
}

impl Drop for LastAnswer {
    fn drop(&mut self) {
        self.send(Err(()), true);
    }
}

/// The reads: the threads running and the requests waiting for one.
#[derive(Default)]
pub(crate) struct Reads {
    lister: Option<Lister>,
    tx: Option<tokio::sync::mpsc::UnboundedSender<Listing>>,
    /// Reads running.
    running: usize,
    /// Requests waiting for a thread, oldest first.
    queue: VecDeque<(PathBuf, Option<OsString>)>,
    /// The folders asked for whose last answer has not come, running or queued.
    asked: HashSet<PathBuf>,
    /// The folders whose read could not start (no thread could be spawned), until the queue
    /// is cleared: they are not asked again meanwhile.
    failed: HashSet<PathBuf>,
}

impl std::fmt::Debug for Reads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reads")
            .field("running", &self.running)
            .field("queue", &self.queue)
            .finish_non_exhaustive()
    }
}

impl Reads {
    /// Reads from now on run `lister` and send their answers to `done`.
    pub(crate) fn start(
        &mut self,
        lister: Lister,
        done: tokio::sync::mpsc::UnboundedSender<Listing>,
    ) {
        self.lister = Some(lister);
        self.tx = Some(done);
    }

    /// Whether `path` was asked for and its last answer has not come.
    pub(crate) fn asked(&self, path: &Path) -> bool {
        self.asked.contains(path)
    }

    /// Whether asking for `path` can do anything: the reads are started and its read did not
    /// fail to start.
    pub(crate) fn can_ask(&self, path: &Path) -> bool {
        self.tx.is_some() && !self.failed.contains(path)
    }

    /// Asks for the folders of `path`, keeping `keep` past the cut; nothing when it is asked
    /// already or cannot be.
    pub(crate) fn ask(&mut self, path: PathBuf, keep: Option<OsString>) {
        if !self.can_ask(&path) || !self.asked.insert(path.clone()) {
            return;
        }
        self.queue.push_back((path, keep));
        self.pump(|_| true);
    }

    /// An answer came; with the `last` one its thread is done. Requests waiting run, those
    /// `wanted` refuses dropped.
    pub(crate) fn answered(&mut self, path: &Path, last: bool, wanted: impl Fn(&Path) -> bool) {
        if last && self.asked.remove(path) {
            self.running = self.running.saturating_sub(1);
        }
        self.pump(wanted);
    }

    /// Drops the requests waiting for a thread and forgets the reads that could not start;
    /// those running finish.
    pub(crate) fn clear_queue(&mut self) {
        for (path, _) in self.queue.drain(..) {
            self.asked.remove(&path);
        }
        self.failed.clear();
    }

    /// Starts waiting requests while fewer than [`MAX_READS`] run.
    fn pump(&mut self, wanted: impl Fn(&Path) -> bool) {
        let (Some(lister), Some(tx)) = (&self.lister, &self.tx) else {
            return;
        };
        while self.running < MAX_READS {
            let Some((path, keep)) = self.queue.pop_front() else {
                return;
            };
            if !wanted(&path) {
                self.asked.remove(&path);
                continue;
            }
            let (lister, tx) = (Arc::clone(lister), tx.clone());
            let target = path.clone();
            let spawned = std::thread::Builder::new()
                .name("deck-dirs".into())
                .spawn(move || {
                    let guard = LastAnswer {
                        tx,
                        path: target,
                        sent: std::cell::Cell::new(false),
                    };
                    let send = |result, last| guard.send(result, last);
                    lister(&guard.path, keep.as_deref(), &send);
                });
            if spawned.is_ok() {
                self.running += 1;
            } else {
                self.asked.remove(&path);
                self.failed.insert(path);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn running(&self) -> usize {
        self.running
    }

    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        self.queue.len()
    }
}
