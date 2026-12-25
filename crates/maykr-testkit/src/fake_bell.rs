use std::sync::{Arc, Mutex, MutexGuard};

use maykr_core::{Bell, BellError, Ring};

/// A bell in memory. It passes the contract in `bell_contract`.
///
/// A clone is a second handle to the same bell: it outlives the daemon that
/// rings it, as a phone does.
#[derive(Debug, Clone, Default)]
pub struct FakeBell {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    arrived: Vec<Ring>,
    /// How often it was rung, whatever came of it.
    tried: u32,
    trouble: Option<BellError>,
}

impl FakeBell {
    pub fn new() -> Self {
        Self::default()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("no test died with it in hand")
    }

    /// Every ring that arrived, in the order it came.
    pub fn arrived(&self) -> Vec<Ring> {
        self.inner().arrived.clone()
    }

    /// How often it was rung, with every ring that did not arrive.
    pub fn tried(&self) -> u32 {
        self.inner().tried
    }

    /// From now on no ring arrives, and this is why; `None` ends it.
    pub fn fail_with(&self, trouble: Option<BellError>) {
        self.inner().trouble = trouble;
    }
}

impl Bell for FakeBell {
    fn channel(&self) -> String {
        "memory".to_owned()
    }

    fn ring(&mut self, ring: &Ring) -> Result<(), BellError> {
        let mut inner = self.inner();
        inner.tried += 1;
        if let Some(trouble) = &inner.trouble {
            return Err(trouble.clone());
        }
        inner.arrived.push(ring.clone());
        Ok(())
    }
}
