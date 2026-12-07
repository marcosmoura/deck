//! `Request::RecentRoots`: the roots of the last spaces created that are still directories.
//! The check runs on the blocking pool, in a task of its own, so a root on a mount that
//! hangs delays only this answer, never the connection's other messages or another client.

use std::path::PathBuf;
use std::sync::Arc;

use deck_core::protocol::{Response, ServerMsg};
use tokio::task::JoinSet;

use super::Shared;
use crate::queue::Queue;

impl Shared {
    /// The recent roots as they are kept, gone directories included.
    pub fn recent_roots(&self) -> Vec<PathBuf> {
        self.st().recent_roots.clone()
    }

    /// Answers `Request::RecentRoots` from a task in `tasks`: the roots that are still
    /// directories, pushed to `queue` once checked.
    pub fn spawn_recent_roots(&self, queue: &Arc<Queue>, tasks: &mut JoinSet<()>) {
        while tasks.try_join_next().is_some() {}
        let roots = self.recent_roots();
        let queue = Arc::clone(queue);
        tasks.spawn(async move {
            let roots = tokio::task::spawn_blocking(move || still_dirs(roots))
                .await
                .unwrap_or_default();
            queue.push_msg(ServerMsg::Response(Response::RecentRoots { roots }));
        });
    }
}

/// The roots of `roots` that are directories (a link to one included), in order.
fn still_dirs(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    roots.into_iter().filter(|r| r.is_dir()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_root_that_is_gone_or_a_file_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b, gone, file) = (
            dir.path().join("a"),
            dir.path().join("b"),
            dir.path().join("gone"),
            dir.path().join("file"),
        );
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        std::fs::write(&file, "x").unwrap();
        assert_eq!(
            still_dirs(vec![b.clone(), gone, file, a.clone()]),
            vec![b, a]
        );
    }
}
