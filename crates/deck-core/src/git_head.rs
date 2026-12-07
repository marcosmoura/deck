//! Reading a repository's branch from its files, without `git`: the `gitdir:` pointer of a
//! worktree's or submodule's `.git` file and the `HEAD` file. Pure parsers; the daemon reads
//! the files.

/// The longest name shown, in characters.
pub const NAME_MAX: usize = 64;

/// What `HEAD` points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// A branch by name, or another ref by its name after `refs/`.
    Branch(String),
    /// A commit, by the first 7 digits of its id.
    Detached(String),
}

impl Head {
    /// How the head is shown: the branch's name, or `@` and the commit's short id.
    pub fn label(&self) -> String {
        match self {
            Self::Branch(name) => name.clone(),
            Self::Detached(id) => format!("@{id}"),
        }
    }
}

/// The directory a `.git` file points to (`gitdir: <path>`), as written: it may be relative
/// to the file's directory.
pub fn gitdir_of(dot_git_file: &str) -> Option<&str> {
    let path = dot_git_file.lines().next()?.strip_prefix("gitdir:")?.trim();
    (!path.is_empty()).then_some(path)
}

/// Parses a `HEAD` file: `ref: refs/heads/<name>` is a branch, another ref under `refs/`
/// shows its name after `refs/`, and a 40 or 64 digit hexadecimal id is a detached head.
/// Names lose their control characters and are cut to [`NAME_MAX`] characters.
pub fn head(head_file: &str) -> Option<Head> {
    let line = head_file.lines().next()?.trim();
    if let Some(target) = line.strip_prefix("ref:") {
        let target = target.trim();
        let name = target
            .strip_prefix("refs/heads/")
            .or_else(|| target.strip_prefix("refs/"))?;
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME_MAX)
            .collect();
        return (!name.is_empty()).then_some(Head::Branch(name));
    }
    let is_id = matches!(line.len(), 40 | 64) && line.bytes().all(|b| b.is_ascii_hexdigit());
    is_id.then(|| Head::Detached(line.chars().take(7).collect::<String>().to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str) -> Option<Head> {
        Some(Head::Branch(name.into()))
    }

    #[test]
    fn branches_are_read_from_their_ref() {
        assert_eq!(head("ref: refs/heads/main\n"), branch("main"));
        assert_eq!(
            head("ref:refs/heads/feat/agent-sidebar"),
            branch("feat/agent-sidebar")
        );
        assert_eq!(head("ref: refs/heads/main\r\n"), branch("main"));
        assert_eq!(head("ref: refs/heads/main").unwrap().label(), "main");
    }

    #[test]
    fn detached_heads_show_seven_digits() {
        let sha1 = "0123456789ABCDEF0123456789abcdef01234567";
        let sha256 = "f".repeat(64);
        assert_eq!(head(sha1), Some(Head::Detached("0123456".into())));
        assert_eq!(head(&format!("{sha1}\n")).unwrap().label(), "@0123456");
        assert_eq!(head(&sha256).unwrap().label(), "@fffffff");
    }

    #[test]
    fn other_refs_show_their_name_after_refs() {
        assert_eq!(
            head("ref: refs/remotes/origin/main\n"),
            branch("remotes/origin/main")
        );
        assert_eq!(head("ref: refs/tags/v1\n"), branch("tags/v1"));
    }

    #[test]
    fn names_are_cut_and_cleaned() {
        let long = format!("ref: refs/heads/{}", "b".repeat(200));
        assert_eq!(head(&long), branch(&"b".repeat(NAME_MAX)));
        assert_eq!(head("ref: refs/heads/a\u{1b}[31mb\u{7}"), branch("a[31mb"));
    }

    #[test]
    fn junk_is_refused() {
        for junk in [
            "",
            "\n",
            "main",
            "ref:",
            "ref: ",
            "ref: refs/heads/",
            "ref: refs/",
            "ref: HEAD",
            "ref: heads/main",
            "0123456",
            &"g".repeat(40),
            &"a".repeat(41),
            &"a".repeat(63),
            "\u{1b}]0;x\u{7}",
        ] {
            assert_eq!(head(junk), None, "{junk:?}");
        }
    }

    #[test]
    fn gitdir_files_name_their_directory() {
        assert_eq!(
            gitdir_of("gitdir: /repo/.git/worktrees/x\n"),
            Some("/repo/.git/worktrees/x")
        );
        assert_eq!(
            gitdir_of("gitdir:../.git/modules/sub"),
            Some("../.git/modules/sub")
        );
        assert_eq!(gitdir_of("gitdir: /a b/.git\r\nmore"), Some("/a b/.git"));
        for junk in [
            "",
            "gitdir:",
            "gitdir:   \n",
            "ref: refs/heads/main",
            "/repo",
        ] {
            assert_eq!(gitdir_of(junk), None, "{junk:?}");
        }
    }
}
