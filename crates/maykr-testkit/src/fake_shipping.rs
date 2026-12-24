use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use maykr_core::{ProjectKey, ShipError, Shipping, is_copy_name};

use crate::shipping_contract::{ShippingBench, tree};

type Files = Vec<(PathBuf, Option<Vec<u8>>)>;

/// A backup target in memory. It passes the contract in
/// `shipping_contract`.
///
/// A clone is a second handle to the same target: it outlives the daemon
/// that ships to it, as a target on another host does.
#[derive(Debug, Clone, Default)]
pub struct FakeShipping {
    inner: Arc<Mutex<Inner>>,
}

#[derive(Debug, Default)]
struct Inner {
    held: BTreeMap<(ProjectKey, String), Files>,
    cut_off: Option<String>,
    /// How often a copy was shipped, one that was there already included.
    shipped: u32,
}

impl FakeShipping {
    pub fn new() -> Self {
        Self::default()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("no test died with it in hand")
    }

    /// From now on the target cannot be reached.
    pub fn make_unreachable(&self) {
        self.inner().cut_off = Some("the test cut it off".to_owned());
    }

    pub fn make_reachable(&self) {
        self.inner().cut_off = None;
    }

    pub fn shipped(&self) -> u32 {
        self.inner().shipped
    }

    fn ask(&self) -> Result<MutexGuard<'_, Inner>, ShipError> {
        let inner = self.inner();
        match &inner.cut_off {
            None => Ok(inner),
            Some(reason) => Err(ShipError::Unreachable {
                target: self.target(),
                reason: reason.clone(),
            }),
        }
    }
}

fn failed(reason: impl Into<String>) -> ShipError {
    ShipError::Failed {
        reason: reason.into(),
    }
}

fn named(name: &str) -> Result<(), ShipError> {
    if is_copy_name(name) {
        return Ok(());
    }
    Err(failed(format!("{name:?} names no copy")))
}

impl Shipping for FakeShipping {
    fn target(&self) -> String {
        "memory".to_owned()
    }

    fn ship(&mut self, project: &ProjectKey, name: &str, from: &Path) -> Result<(), ShipError> {
        named(name)?;
        let mut inner = self.ask()?;
        inner.shipped += 1;
        let files = tree(from);
        let key = (project.clone(), name.to_owned());
        match inner.held.get(&key) {
            Some(held) if *held != files => Err(failed(format!(
                "another copy lies there under the name {name}"
            ))),
            _ => {
                inner.held.insert(key, files);
                Ok(())
            }
        }
    }

    fn held(&self, project: &ProjectKey) -> Result<Vec<String>, ShipError> {
        let inner = self.ask()?;
        let names = inner.held.keys().filter(|(of, _)| of == project);
        Ok(names.map(|(_, name)| name.clone()).collect())
    }

    fn remove(&mut self, project: &ProjectKey, name: &str) -> Result<(), ShipError> {
        named(name)?;
        let key = (project.clone(), name.to_owned());
        self.ask()?.held.remove(&key);
        Ok(())
    }

    fn fetch(&self, project: &ProjectKey, name: &str, to: &Path) -> Result<(), ShipError> {
        named(name)?;
        let inner = self.ask()?;
        let Some(files) = inner.held.get(&(project.clone(), name.to_owned())) else {
            return Err(ShipError::NoCopy {
                project: project.clone(),
                name: name.to_owned(),
            });
        };
        if to.exists() {
            return Err(failed(format!("there is something at {to:?} already")));
        }
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(to)?;
            for (path, bytes) in files {
                match bytes {
                    None => fs::create_dir_all(to.join(path))?,
                    Some(bytes) => {
                        let path = to.join(path);
                        if let Some(dir) = path.parent() {
                            fs::create_dir_all(dir)?;
                        }
                        fs::write(path, bytes)?;
                    }
                }
            }
            Ok(())
        };
        write().map_err(|error| failed(error.to_string()))
    }
}

/// The fake on the bench of the Shipping contract.
#[derive(Debug, Default)]
pub struct FakeShippingBench {
    target: FakeShipping,
}

impl FakeShippingBench {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ShippingBench for FakeShippingBench {
    fn target(&mut self) -> &mut dyn Shipping {
        &mut self.target
    }

    fn cut_off(&mut self) {
        self.target.make_unreachable();
    }
}
