//! The mint of forge tokens on GitHub, without a network and without a
//! key in the repository: the forge is a fake behind the transport (and,
//! for the HTTPS transport itself, a listener on this host alone), and
//! the keys of the Apps are made when the tests run.

mod contract;
mod https;
mod mint;
mod support;
