use crate::settings::ExcludeRule;
use anyhow::Result;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use std::path::Path;

/// Compiled exclusion rules, checked once per directory entry during the walk.
pub struct Excluder {
    names: GlobSet,
    paths: GlobSet,
    sibling: Vec<(String, String)>,
}

impl Excluder {
    pub fn new(rules: &[ExcludeRule]) -> Result<Self> {
        let mut names = GlobSetBuilder::new();
        let mut paths = GlobSetBuilder::new();
        let mut sibling = Vec::new();
        for r in rules.iter().filter(|r| r.enabled && !r.pattern.trim().is_empty()) {
            let pat = r.pattern.trim();
            if let Some(s) = &r.when_sibling {
                sibling.push((pat.to_lowercase(), s.clone()));
                continue;
            }
            let glob = GlobBuilder::new(pat)
                .case_insensitive(true)
                .literal_separator(true)
                .build()?;
            if pat.contains('/') || pat.contains('\\') {
                paths.add(glob);
            } else {
                names.add(glob);
            }
        }
        Ok(Excluder { names: names.build()?, paths: paths.build()?, sibling })
    }

    pub fn none() -> Self {
        Excluder::new(&[]).unwrap()
    }

    /// Should the directory `name` at `path` (whose siblings are `siblings`) be skipped?
    pub fn excluded_dir(&self, name: &str, path: &Path, siblings: &[String]) -> bool {
        if self.names.is_match(name) {
            return true;
        }
        if !self.paths.is_empty() && self.paths.is_match(path) {
            return true;
        }
        if !self.sibling.is_empty() {
            let lname = name.to_lowercase();
            for (n, s) in &self.sibling {
                if *n == lname && siblings.iter().any(|x| x == s) {
                    return true;
                }
            }
        }
        false
    }
}
