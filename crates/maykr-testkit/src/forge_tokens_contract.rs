//! The contract of the mint of forge tokens (`maykr_core::ForgeTokens`): what
//! every mint must do, the in-memory fake and a real adapter alike.
//!
//! ```text
//! maykr_testkit::forge_tokens_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! What a token may do is the forge's to say, not the mint's. So the cases
//! run on a bench (`ForgeTokensBench`) that knows which repositories the
//! mint is configured with and can tell what the forge would take a secret
//! for. The expression is called once per case and must give a new bench
//! that has minted nothing.

use maykr_core::{
    FORGE_TOKEN_MAX_LIFE, ForgeTokenError, ForgeTokens, ProjectKey, Repository, Timestamp,
};

/// What the contract needs besides the mint itself.
pub trait ForgeTokensBench {
    fn tokens(&mut self) -> &mut dyn ForgeTokens;

    /// A Project the mint is configured with, and its repository.
    fn project(&self) -> (ProjectKey, Repository);

    /// Another Project of the mint, with another repository.
    fn other_project(&self) -> (ProjectKey, Repository);

    /// A repository on the same forge that belongs to no Project.
    fn stranger(&self) -> Repository;

    /// The one repository the forge takes this secret for, to write its
    /// contents. `None` for a text the forge never gave out.
    fn scope(&self, secret: &str) -> Option<Repository>;

    /// How many tokens the forge gave out so far.
    fn minted(&self) -> usize;

    /// From now on the forge cannot be reached.
    fn cut_off(&mut self);
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn ForgeTokensBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the ForgeTokens contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a new bench in a box.
        #[macro_export]
        macro_rules! forge_tokens_contract {
            ($make:expr) => {
                $(
                    #[test]
                    fn $name() {
                        $crate::forge_tokens_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
        }
    };
}

cases![
    a_token_is_for_the_repository_of_the_project_and_for_no_other,
    every_mint_gives_a_new_token,
    a_token_is_short_lived,
    a_repository_that_is_not_the_projects_gets_no_token,
    the_repository_of_another_project_gets_no_token,
    a_project_the_mint_does_not_know_gets_no_token,
    a_mint_that_cannot_reach_the_forge_says_so_and_gives_nothing,
];

/// Runs one case of the contract on a new bench. Panics when the mint
/// breaks the contract, and when there is no case of that name.
pub fn run_case(name: &str, bench: &mut dyn ForgeTokensBench) {
    let Some((_, case)) = CASES.iter().find(|(case, _)| *case == name) else {
        panic!("the ForgeTokens contract has no case {name:?}");
    };
    case(bench);
}

const NOW: Timestamp = Timestamp::from_unix_millis(1_798_000_000_000);

fn not_allowed(project: &ProjectKey, repository: &Repository) -> ForgeTokenError {
    ForgeTokenError::NotAllowed {
        project: project.clone(),
        repository: repository.clone(),
    }
}

fn a_token_is_for_the_repository_of_the_project_and_for_no_other(bench: &mut dyn ForgeTokensBench) {
    let (project, repository) = bench.project();
    let (other, theirs) = bench.other_project();

    let token = bench
        .tokens()
        .mint(&project, &repository, NOW)
        .expect("a token");

    assert!(!token.secret.is_empty() && !token.username.is_empty());
    assert_eq!(bench.scope(&token.secret), Some(repository));
    assert_eq!(bench.minted(), 1);
    // Each Project gets a token for its own.
    let token = bench.tokens().mint(&other, &theirs, NOW).expect("a token");
    assert_eq!(bench.scope(&token.secret), Some(theirs));
}

fn every_mint_gives_a_new_token(bench: &mut dyn ForgeTokensBench) {
    let (project, repository) = bench.project();

    let first = bench
        .tokens()
        .mint(&project, &repository, NOW)
        .expect("a token");
    let second = bench
        .tokens()
        .mint(&project, &repository, NOW)
        .expect("a token");

    assert_ne!(first.secret, second.secret, "nothing is cached");
    assert_eq!(bench.minted(), 2);
    assert_eq!(bench.scope("a text nobody minted"), None);
}

fn a_token_is_short_lived(bench: &mut dyn ForgeTokensBench) {
    let (project, repository) = bench.project();

    let token = bench
        .tokens()
        .mint(&project, &repository, NOW)
        .expect("a token");

    let life = u64::try_from(FORGE_TOKEN_MAX_LIFE.as_millis()).expect("an hour");
    let latest = Timestamp::from_unix_millis(NOW.unix_millis() + life);
    assert!(token.expires > NOW, "it is not dead when it is made");
    assert!(
        token.expires <= latest,
        "{:?} is past {latest:?}",
        token.expires
    );
}

fn a_repository_that_is_not_the_projects_gets_no_token(bench: &mut dyn ForgeTokensBench) {
    let (project, _) = bench.project();
    let stranger = bench.stranger();

    let refused = bench.tokens().mint(&project, &stranger, NOW);

    assert_eq!(refused, Err(not_allowed(&project, &stranger)));
    assert_eq!(bench.minted(), 0, "the forge was not even asked");
}

fn the_repository_of_another_project_gets_no_token(bench: &mut dyn ForgeTokensBench) {
    let (project, _) = bench.project();
    let (_, theirs) = bench.other_project();

    let refused = bench.tokens().mint(&project, &theirs, NOW);

    assert_eq!(refused, Err(not_allowed(&project, &theirs)));
    assert_eq!(bench.minted(), 0);
}

fn a_project_the_mint_does_not_know_gets_no_token(bench: &mut dyn ForgeTokensBench) {
    let (_, repository) = bench.project();
    let unknown: ProjectKey = "no-such-project".parse().expect("a project key");

    let refused = bench.tokens().mint(&unknown, &repository, NOW);

    assert_eq!(refused, Err(not_allowed(&unknown, &repository)));
    assert_eq!(bench.minted(), 0);
}

fn a_mint_that_cannot_reach_the_forge_says_so_and_gives_nothing(bench: &mut dyn ForgeTokensBench) {
    let (project, repository) = bench.project();
    let stranger = bench.stranger();

    bench.cut_off();

    let cut = bench.tokens().mint(&project, &repository, NOW);
    assert!(
        matches!(cut, Err(ForgeTokenError::Unavailable { .. })),
        "{cut:?}"
    );
    // What is not allowed is refused without the forge.
    let refused = bench.tokens().mint(&project, &stranger, NOW);
    assert_eq!(refused, Err(not_allowed(&project, &stranger)));
    assert_eq!(bench.minted(), 0);
}
