//! The org's Issues: problems to fix, each open while its condition holds, ranked by
//! [`types::IssuePriority`]. The Issues tab and the sidebar Bell read them, the hourly sweep reports
//! each one opening, clearing and crossing its priority's email threshold (`IssueOperation`), and
//! the CSV export lists them. The sweep emails the Issues it reports stuck, and a weekly digest of
//! the open ones ([`email`]).

pub mod email;
pub mod export;
pub mod handlers;
pub mod items;
pub mod service;
pub mod sweep;
pub mod types;
