//! The error shared by every caller waiting on a failed load.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

/// A loader's error, shared by every caller that waited for that load.
///
/// Failed loads are never cached: the next call for the key runs the loader again.
#[derive(Clone)]
pub struct LoadError {
    source: Arc<dyn Error + Send + Sync>,
}

impl LoadError {
    pub(crate) fn new(source: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self {
            source: Arc::from(source.into()),
        }
    }

    /// Returns the loader's original error.
    #[must_use]
    pub fn inner(&self) -> &(dyn Error + Send + Sync + 'static) {
        &*self.source
    }
}

impl fmt::Debug for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("LoadError").field(&self.source).finish()
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "loader failed: {}", self.source)
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_original_error() {
        let error = LoadError::new(std::io::Error::other("database down"));
        assert_eq!(error.to_string(), "loader failed: database down");
        assert_eq!(error.clone().inner().to_string(), "database down");
        assert!(error.source().is_some());
    }
}
