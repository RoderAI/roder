//! Parameter descriptions shared by several tool schemas, so each fact is
//! worded once and stays identical wherever it is advertised.

/// Path forms the workspace file tools accept.
pub(crate) const PATH_FORMS: &str = "Relative to the workspace root; absolute, `~/`, `user://` ($HOME) and `workspace://` paths also work.";

/// Pagination offset for paged listings and searches.
pub(crate) const PAGE_OFFSET: &str = "Zero-based offset for pagination.";
