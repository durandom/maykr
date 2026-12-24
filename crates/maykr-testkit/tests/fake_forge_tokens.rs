//! The in-memory mint passes the contract of the ForgeTokens facade, and
//! gives a test the handles a real mint has no verbs for.

use maykr_core::{ForgeTokens, ProjectKey, Repository, Timestamp};
use maykr_testkit::{FakeForgeTokens, FakeForgeTokensBench};

maykr_testkit::forge_tokens_contract!(|| Box::new(FakeForgeTokensBench::new()));

#[test]
fn a_clone_is_a_handle_to_the_same_mint_and_a_cut_can_be_undone() {
    let project: ProjectKey = "maykr".parse().unwrap();
    let repository: Repository = "forge.example/slayer/maykr".parse().unwrap();
    let kept = FakeForgeTokens::new();
    let mut given = kept.clone();
    kept.allow(&project, &repository);
    let now = Timestamp::from_unix_millis(1_000);

    kept.make_unavailable();
    assert!(given.mint(&project, &repository, now).is_err());
    kept.make_available();
    let token = given.mint(&project, &repository, now).unwrap();

    assert_eq!(kept.scope(&token.secret), Some(repository.clone()));
    assert_eq!(kept.minted(), [(token.secret, repository, token.expires)]);
}
