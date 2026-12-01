use crate::{
    lookup::{LookupError, Lookups},
    server::{Context, ReviewCompletion, protocol, stopped},
    transport::Transport,
};
use clankerdiff_core::{DiffDocument, RepoPath, ReviewTarget};
use clankerdiff_protocol::{
    client::ClientCommand,
    server::ServerEvent,
    shared::{Event, LIVE_PROTOCOL_VERSION, RemoteError, RemoteErrorCode},
};
use clankerdiff_watch::RepositoryState;
use std::{collections::VecDeque, future::Future, pin::Pin, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{MissedTickBehavior, interval, timeout},
};
use tokio_util::sync::CancellationToken;

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const HEARTBEAT: Duration = Duration::from_secs(15);
const SEND_TIMEOUT: Duration = Duration::from_secs(60);

type Command = Pin<Box<dyn Future<Output = CommandResult> + Send>>;

struct CommandResult {
    result: Result<(), RemoteError>,
    state: Option<watch::Receiver<RepositoryState>>,
    completion: Option<ReviewCompletion>,
}

pub(crate) async fn accept<T: Transport>(context: Arc<Context>, mut transport: T, stop: CancellationToken) {
    let result = tokio::select! {
        result = session(&context, &mut transport) => Some(result),
        () = stop.cancelled() => None,
    };
    if let Some(Err(error)) = result {
        let _ = publish(&mut transport, Event::Error(error)).await;
    }
    transport.close().await;
}

async fn session<T: Transport>(context: &Context, transport: &mut T) -> Result<(), RemoteError> {
    let target = handshake(context, transport).await?;
    let state = context.watcher.subscribe(target.clone()).await.map_err(watcher_error)?;
    serve(context, transport, state, target).await
}

async fn handshake<T: Transport>(context: &Context, transport: &mut T) -> Result<ReviewTarget, RemoteError> {
    let hello = timeout(HANDSHAKE_TIMEOUT, transport.recv()).await.map_err(|_| stopped())??;
    let ClientCommand::Initialize { protocol_version, target } = hello else {
        return Err(protocol("expected Hello"));
    };
    if protocol_version != LIVE_PROTOCOL_VERSION {
        return Err(RemoteError::new(RemoteErrorCode::UnsupportedVersion, "unsupported live protocol version"));
    }
    publish(
        transport,
        Event::Initialize { protocol_version: LIVE_PROTOCOL_VERSION, repository_root: context.root.to_string() },
    )
    .await?;
    Ok(target)
}

async fn serve<T: Transport>(
    context: &Context,
    transport: &mut T,
    mut state: watch::Receiver<RepositoryState>,
    mut target: ReviewTarget,
) -> Result<(), RemoteError> {
    let mut lookups = Lookups::default();
    let mut published: Option<Arc<DiffDocument>> = None;
    let mut listed: Option<Arc<[RepoPath]>> = None;
    let mut health: Option<RemoteError> = None;
    let mut running: Option<Command> = None;
    let mut queued: VecDeque<ClientCommand> = VecDeque::new();
    let mut finished: Option<CommandResult> = None;
    let mut heartbeat = interval(HEARTBEAT);
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await;

    loop {
        let current = state.borrow_and_update().clone();
        if published.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &current.snapshot)) {
            publish(transport, Event::Document(current.snapshot.clone())).await?;
            published = Some(current.snapshot.clone());
        }
        if listed.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &current.files) && **old != *current.files) {
            publish(transport, Event::Files(current.files.clone())).await?;
            listed = Some(current.files.clone());
        }
        let latest = current.error.as_ref().map(watcher_error);
        if latest != health {
            health = latest.clone();
            publish(transport, Event::Health { error: latest }).await?;
        }
        if let Some(finished) = finished.take() {
            let acknowledgement = publish(transport, Event::RequestResult(finished.result.clone())).await;
            if let Some(completion) = finished.completion {
                context.publish_completion(completion).await?;
                acknowledgement?;
                return Ok(());
            }
            acknowledgement?;
        }
        if running.is_none()
            && let Some(command) = queued.pop_front()
        {
            running = Some(start(context, target.clone(), command)?);
        }
        tokio::select! {
            changed = state.changed() => if changed.is_err() { return Err(stopped()); },
            command = transport.recv() => match command? {
                ClientCommand::Lookup { id, request } => lookups.submit(context, id, request, current.snapshot.clone()),
                command => queued.push_back(command),
            },
            Some((id, result)) = lookups.next() => {
                publish(transport, Event::Lookup { id, result: result.map_err(RemoteError::from) }).await?;
            }
            result = async {
                match running.as_mut() {
                    Some(command) => command.await,
                    None => std::future::pending().await,
                }
            } => {
                let CommandResult {
                    result,
                    state: next,
                    completion,
                } = result;
                if let Some(next) = next {
                    target = next.borrow().snapshot.target.clone();
                    state = next;
                    published = None;
                    health = None;
                }
                finished = Some(CommandResult {
                    result,
                    state: None,
                    completion,
                });
                running = None;
            }
            _ = heartbeat.tick() => {
                publish(transport, Event::Health { error: health.clone() }).await?;
            }
        }
    }
}

fn start(context: &Context, current_target: ReviewTarget, command: ClientCommand) -> Result<Command, RemoteError> {
    match command {
        ClientCommand::Initialize { .. } => Err(protocol("repeated Hello")),
        ClientCommand::Lookup { .. } => Err(protocol("lookups are not repository requests")),
        ClientCommand::SetTarget(target) => {
            let watcher = context.watcher.clone();
            Ok(Box::pin(async move {
                match watcher.subscribe(target).await {
                    Ok(state) => CommandResult { result: Ok(()), state: Some(state), completion: None },
                    Err(error) => CommandResult { result: Err(watcher_error(error)), state: None, completion: None },
                }
            }))
        }
        ClientCommand::SetBase(_) | ClientCommand::Refresh => {
            let watcher = context.watcher.clone();
            Ok(Box::pin(async move {
                let result = if let ClientCommand::SetBase(selection) = command {
                    watcher.set_base(selection).await
                } else {
                    watcher.refresh(current_target).await
                };
                CommandResult { result: result.map_err(watcher_error), state: None, completion: None }
            }))
        }
        ClientCommand::Apply(action) => {
            let repository = context.repository.clone();
            let watcher = context.watcher.clone();
            Ok(Box::pin(async move {
                let result = async {
                    repository
                        .apply(action)
                        .await
                        .map_err(|error| RemoteError::new(RemoteErrorCode::Git, error.to_string()))?;
                    let _ = watcher.refresh(current_target).await;
                    Ok(())
                }
                .await;
                CommandResult { result, state: None, completion: None }
            }))
        }
        ClientCommand::Submit(submission) => {
            Ok(complete(context, ReviewCompletion::Submitted { target: current_target, submission }))
        }
        ClientCommand::Cancel => Ok(complete(context, ReviewCompletion::Cancelled { target: current_target })),
    }
}

fn complete(context: &Context, completion: ReviewCompletion) -> Command {
    let result = context.reserve_completion();
    Box::pin(async move {
        let completion = result.is_ok().then_some(completion);
        CommandResult { result, state: None, completion }
    })
}

async fn publish<T: Transport>(transport: &mut T, event: ServerEvent) -> Result<(), RemoteError> {
    timeout(SEND_TIMEOUT, transport.send(event)).await.map_err(|_| stopped())?
}

fn watcher_error(error: impl ToString) -> RemoteError {
    let message = error.to_string();
    drop(error);
    RemoteError::new(RemoteErrorCode::Watcher, message)
}

impl From<LookupError> for RemoteError {
    fn from(error: LookupError) -> Self {
        let code = match error {
            LookupError::Busy => RemoteErrorCode::Busy,
            LookupError::UnknownExternal(_) => RemoteErrorCode::Protocol,
            LookupError::Unavailable { .. } => RemoteErrorCode::Git,
        };
        Self::new(code, error.to_string())
    }
}
