//! The transport in memory passes the contract of the Transport facade.

use vega_api::InMemory;
use vega_testkit::transport_contract::echo;

vega_testkit::transport_contract!(|| Box::new(InMemory::new(echo)));
