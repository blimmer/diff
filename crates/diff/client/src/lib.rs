mod client;
mod error;
mod header;
mod platform;
pub mod protocol;
mod state;
pub mod transport;

pub use clankerdiff_core::{
    BaseSelection, DiffDocument, DiffReviewEvent, DiffScope, Lookup, LookupAnswer, LookupReply, LookupRequest,
    RepoPath, RepositoryAction, ReviewCapabilities, ReviewTarget,
};
pub use client::{ClientSubscription, DiffClient};
pub use error::ClientError;
pub use header::{ConnectionHeader, ConnectionHeaderError};
pub use protocol::shared::{RemoteError, RemoteErrorCode};
pub use state::{ClientOptions, ClientState, ConnectionState, ReconnectPolicy};
pub use transport::{ClientMessageTransport, MaybeSend};
