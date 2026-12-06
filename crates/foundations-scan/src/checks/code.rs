use crate::{Project, State};

/// GitHub reads CODEOWNERS from the repository root, `.github/`, or `docs/`.
pub(crate) fn codeowners(p: &Project<'_>) -> Option<State> {
    if p.files.is_empty() {
        return None;
    }
    let found = ["CODEOWNERS", ".github/CODEOWNERS", "docs/CODEOWNERS"]
        .iter()
        .any(|path| p.has(path));
    Some(if found { State::Checked } else { State::Failing })
}
