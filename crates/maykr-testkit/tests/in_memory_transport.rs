//! The transport in memory passes the contract of the Transport facade.

use maykr_api::InMemory;
use maykr_testkit::transport_contract::echo;

maykr_testkit::transport_contract!(|| Box::new(InMemory::new(echo)));

/// A client holds its transport in a box: that is a transport, too.
mod in_a_box {
    use super::{InMemory, echo};
    use maykr_api::Transport;

    fn boxed() -> Box<dyn Transport> {
        Box::new(InMemory::new(echo))
    }

    maykr_testkit::transport_contract!(|| Box::new(boxed()));
}
