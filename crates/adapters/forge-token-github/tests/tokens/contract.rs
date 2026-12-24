//! The mint passes the contract of the ForgeTokens facade, on a forge in
//! memory that checks the JWT of the App as the real one does.

maykr_testkit::forge_tokens_contract!(|| Box::new(crate::support::Bench::new()));
