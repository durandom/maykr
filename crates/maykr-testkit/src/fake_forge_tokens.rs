use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use maykr_core::{
    FORGE_TOKEN_MAX_LIFE, ForgeToken, ForgeTokenError, ForgeTokens, ProjectKey, Repository,
    Timestamp,
};

use crate::forge_tokens_contract::ForgeTokensBench;

/// A mint of forge tokens in memory, and the forge that takes them. It
/// passes the contract in `forge_tokens_contract`.
///
/// A clone is a second handle to the same mint: a test keeps one and gives
/// the other to an API. Its secrets are numbered, not random: a test may
/// read them, nothing may guess them in earnest.
#[derive(Debug, Clone, Default)]
pub struct FakeForgeTokens {
    inner: Rc<RefCell<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    /// The repository of each Project the mint is configured with.
    allowed: BTreeMap<ProjectKey, Repository>,
    /// Every token given out: its secret, what it is for, when it ends.
    minted: Vec<(String, Repository, Timestamp)>,
    unavailable: bool,
}

impl FakeForgeTokens {
    /// A mint that knows no Project.
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on the Project's repository is this one.
    pub fn allow(&self, project: &ProjectKey, repository: &Repository) {
        let mut inner = self.inner.borrow_mut();
        inner.allowed.insert(project.clone(), repository.clone());
    }

    /// The repository the forge takes a secret for.
    pub fn scope(&self, secret: &str) -> Option<Repository> {
        let inner = self.inner.borrow();
        let found = inner.minted.iter().find(|(minted, _, _)| minted == secret);
        found.map(|(_, repository, _)| repository.clone())
    }

    /// Every token given out, in order: its secret, its repository and
    /// when it ends.
    pub fn minted(&self) -> Vec<(String, Repository, Timestamp)> {
        self.inner.borrow().minted.clone()
    }

    /// Cuts the forge off: no token can be minted.
    pub fn make_unavailable(&self) {
        self.inner.borrow_mut().unavailable = true;
    }

    /// Brings the forge back.
    pub fn make_available(&self) {
        self.inner.borrow_mut().unavailable = false;
    }
}

impl ForgeTokens for FakeForgeTokens {
    fn mint(
        &mut self,
        project: &ProjectKey,
        repository: &Repository,
        now: Timestamp,
    ) -> Result<ForgeToken, ForgeTokenError> {
        let mut inner = self.inner.borrow_mut();
        if inner.allowed.get(project) != Some(repository) {
            return Err(ForgeTokenError::NotAllowed {
                project: project.clone(),
                repository: repository.clone(),
            });
        }
        if inner.unavailable {
            return Err(ForgeTokenError::Unavailable {
                reason: "the test cut the forge off".to_owned(),
            });
        }
        let life = u64::try_from(FORGE_TOKEN_MAX_LIFE.as_millis()).unwrap_or(u64::MAX);
        let expires = Timestamp::from_unix_millis(now.unix_millis().saturating_add(life));
        let secret = format!("forge-token-{:04}", inner.minted.len() + 1);
        let record = (secret.clone(), repository.clone(), expires);
        inner.minted.push(record);
        Ok(ForgeToken {
            username: "token".to_owned(),
            secret,
            expires,
        })
    }
}

/// The fake on the bench of the ForgeTokens contract: two Projects, each
/// with a repository of its own.
#[derive(Debug)]
pub struct FakeForgeTokensBench {
    tokens: FakeForgeTokens,
}

impl FakeForgeTokensBench {
    pub fn new() -> Self {
        let bench = Self {
            tokens: FakeForgeTokens::new(),
        };
        for (project, repository) in [bench.project(), bench.other_project()] {
            bench.tokens.allow(&project, &repository);
        }
        bench
    }
}

impl Default for FakeForgeTokensBench {
    fn default() -> Self {
        Self::new()
    }
}

fn pair(project: &str, repository: &str) -> (ProjectKey, Repository) {
    let project = project.parse().expect("a project key");
    (project, repository.parse().expect("a repository"))
}

impl ForgeTokensBench for FakeForgeTokensBench {
    fn tokens(&mut self) -> &mut dyn ForgeTokens {
        &mut self.tokens
    }

    fn project(&self) -> (ProjectKey, Repository) {
        pair("maykr", "forge.example/slayer/maykr")
    }

    fn other_project(&self) -> (ProjectKey, Repository) {
        pair("orrery", "forge.example/slayer/orrery")
    }

    fn stranger(&self) -> Repository {
        pair("x", "forge.example/slayer/dotfiles").1
    }

    fn scope(&self, secret: &str) -> Option<Repository> {
        self.tokens.scope(secret)
    }

    fn minted(&self) -> usize {
        self.tokens.minted().len()
    }

    fn cut_off(&mut self) {
        self.tokens.make_unavailable();
    }
}
