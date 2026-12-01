mod args;
mod preferences;
mod protocol;
mod session;
mod tui;

use args::{CapabilitiesArgs, Cli, Command, ConnectArgs, MarkdownArgs, OutputFormat, ReviewArgs, TuiPlacement, Ui};
use clankerdiff_client::DiffClient;
use clankerdiff_core::{BaseSelection, DiffReviewEvent, DiffScope, ReviewSubmission};
use clankerdiff_git::GitRepository;
use clankerdiff_markdown::{MarkdownDocument, MarkdownReviewDecision, MarkdownReviewSubmission, outline};
use clankerdiff_protocol::{CapabilityResponse, PROTOCOL_VERSION, ReviewOutcome, ReviewResponse};
use clankerdiff_server::{DiffServer, ReviewCompletion, ServerOptions, StreamTransport};
use clap::Parser;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};
use thiserror::Error;
use tokio::runtime::Runtime;
#[cfg(feature = "desktop")]
use tokio::task::block_in_place;

fn main() -> ExitCode {
    if let Some(exit) = clankerdiff_lspd::run_if_requested() {
        return exit;
    }
    let command = Cli::parse().command;
    match Runtime::new().map_err(AppError::from).and_then(|runtime| runtime.block_on(dispatch(command))) {
        Ok(exit) => exit,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn dispatch(command: Command) -> Result<ExitCode, AppError> {
    match command {
        Command::Serve(args) if args.stdio => serve_stdio(&args.repository, base(args.base)).await,
        Command::Serve(args) => {
            let format = args.format;
            let mut server = DiffServer::open(args.repository, ServerOptions::with_base(base(args.base))).await?;
            let repository_root = PathBuf::from(server.repository_root());
            let listener = server.listen(args.listen).await?;
            eprintln!(
                "Serving repository at ws://{}/ws (trusted network only; no authentication)",
                listener.local_addr()
            );
            let completion = tokio::select! {
                result = server.next_review() => Some(result?),
                result = tokio::signal::ctrl_c() => {
                    result?;
                    None
                }
            };
            listener.shutdown().await?;
            server.shutdown().await?;
            let Some(completion) = completion else {
                return Ok(ExitCode::SUCCESS);
            };
            let (target, submission) = match completion {
                ReviewCompletion::Submitted { target, submission } => (target, Some(submission)),
                ReviewCompletion::Cancelled { target } => (target, None),
            };
            let scope = target.scope().unwrap_or_default();
            let response = diff_response(repository_root, scope, submission);
            write_review_response(&response, format)?;
            Ok(exit_code(response.outcome()))
        }
        Command::Connect(args) => Ok(exit_code(connect(args).await?)),
        Command::Review(args) => {
            let format = args.format;
            let response = run(args).await?;
            write_review_response(&response, format)?;
            Ok(exit_code(response.outcome()))
        }
        Command::Markdown(args) => {
            let format = args.format;
            let response = run_markdown(&args)?;
            write_review_response(&response, format)?;
            Ok(exit_code(response.outcome()))
        }
        Command::Capabilities(args) => {
            write_capabilities(&args)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Attach(args) => {
            tui::attach(args.socket_path).await?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn base(value: Option<String>) -> BaseSelection {
    value.map_or(BaseSelection::Auto, BaseSelection::Ref)
}

async fn serve_stdio(repository: &Path, base: BaseSelection) -> Result<ExitCode, AppError> {
    let server = DiffServer::open(repository, ServerOptions::with_base(base)).await?;
    server.serve(StreamTransport::new(tokio::io::stdin(), tokio::io::stdout())).await?;
    server.shutdown().await?;
    Ok(ExitCode::SUCCESS)
}

async fn connect(args: ConnectArgs) -> Result<ReviewOutcome, AppError> {
    #[cfg(not(feature = "desktop"))]
    if args.ui == Ui::Desktop {
        return Err(AppError::DesktopDisabled);
    }
    let client = DiffClient::connect_with_headers(&args.url, args.scope.into(), args.headers).await?;
    if let Some(base) = args.base {
        client.set_base(BaseSelection::Ref(base)).await?;
    }
    let outcome = match args.ui {
        Ui::Tui => tui::run_client(&client),
        #[cfg(feature = "desktop")]
        Ui::Desktop => Ok(block_in_place(|| clankerdiff_desktop::run_client_review(client.clone()))),
        #[cfg(not(feature = "desktop"))]
        Ui::Desktop => return Err(AppError::DesktopDisabled),
    };
    let submission = outcome?;
    let outcome = diff_outcome(submission.as_ref());
    let event = submission.map_or(DiffReviewEvent::Cancel, DiffReviewEvent::SubmitReview);
    client.handle(event).await?;
    client.close().await?;
    Ok(outcome)
}

async fn run(args: ReviewArgs) -> Result<ReviewResponse, AppError> {
    let repository = GitRepository::discover(&args.repository).await?;
    let root = repository.root().to_path_buf();
    let base = base(args.base);
    let submission = match args.ui {
        #[cfg(not(feature = "desktop"))]
        Ui::Desktop => return Err(AppError::DesktopDisabled),
        #[cfg(feature = "desktop")]
        Ui::Desktop => block_in_place(|| {
            clankerdiff_desktop::run_review(clankerdiff_desktop::args::CliArgs {
                repository: root.clone(),
                scope: args.scope,
                commits: args.commits,
                base,
                connect: None,
            })
        }),
        Ui::Tui => match args.tui_placement {
            TuiPlacement::Current => {
                let server = DiffServer::open(&root, ServerOptions::with_base(base)).await?;
                let transport = server.connect()?;
                let target = server.initial_target(args.scope, args.commits);
                let client = DiffClient::from_transport(transport, target.into()).await?;
                let outcome = tui::run_client(&client);
                client.close().await?;
                server.shutdown().await?;
                outcome?
            }
            TuiPlacement::External => {
                session::run(&root, args.scope, args.commits, base, |socket_path| {
                    tui::launch(socket_path).map_err(|error| error.to_string())
                })
                .await?
            }
        },
    };
    Ok(diff_response(root, args.scope, submission))
}

fn diff_response(repository_root: PathBuf, scope: DiffScope, submission: Option<ReviewSubmission>) -> ReviewResponse {
    ReviewResponse::Diff {
        protocol_version: PROTOCOL_VERSION,
        outcome: diff_outcome(submission.as_ref()),
        repository_root,
        scope,
        submission,
    }
}

fn diff_outcome(submission: Option<&ReviewSubmission>) -> ReviewOutcome {
    submission.map_or(ReviewOutcome::Cancelled, |submission| {
        if submission.comments.is_empty() { ReviewOutcome::Approved } else { ReviewOutcome::ChangesRequested }
    })
}

fn run_markdown(args: &MarkdownArgs) -> Result<ReviewResponse, AppError> {
    let (source, physical_source_path, file_name) = if args.path == "-" {
        if args.ui == Ui::Tui {
            return Err(AppError::MarkdownStdinTui);
        }
        let mut bytes = Vec::new();
        io::stdin().lock().read_to_end(&mut bytes)?;
        (decode_markdown(bytes)?, None, None)
    } else {
        let path = Path::new(&args.path);
        if path.is_dir() {
            return Err(AppError::MarkdownDirectory(args.path.clone()));
        }
        let bytes = fs::read(path)?;
        let file_name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        (decode_markdown(bytes)?, Some(args.path.clone()), file_name)
    };
    let source_path = args.source_path.clone().or(physical_source_path);
    let provisional = MarkdownDocument::parse(source.clone()).with_metadata(source_path.clone(), None);
    let title = args.title.clone().or_else(|| {
        outline(&provisional).into_iter().find(|heading| heading.level == 1).map(|heading| heading.title).or(file_name)
    });
    let document = MarkdownDocument::parse(source).with_metadata(source_path.clone(), title);
    let submission = match args.ui {
        Ui::Tui => tui::run_markdown(Arc::new(document))?,
        #[cfg(feature = "desktop")]
        Ui::Desktop => block_in_place(|| clankerdiff_desktop::run_markdown_review(document)),
        #[cfg(not(feature = "desktop"))]
        Ui::Desktop => return Err(AppError::DesktopDisabled),
    };
    let outcome = submission.as_ref().map_or(ReviewOutcome::Cancelled, |submission| match submission.decision {
        MarkdownReviewDecision::Approved => ReviewOutcome::Approved,
        MarkdownReviewDecision::ChangesRequested => ReviewOutcome::ChangesRequested,
    });
    Ok(ReviewResponse::Markdown { protocol_version: PROTOCOL_VERSION, outcome, source_path, submission })
}

fn decode_markdown(bytes: Vec<u8>) -> Result<String, AppError> {
    String::from_utf8(bytes).map_err(|error| AppError::InvalidMarkdownUtf8(error.utf8_error()))
}

fn write_review_response(response: &ReviewResponse, format: OutputFormat) -> Result<(), AppError> {
    match format {
        OutputFormat::Json => write_json(response),
        OutputFormat::Text => {
            match response {
                ReviewResponse::Diff { submission: Some(submission), .. } => println!("{}", text_feedback(submission)),
                ReviewResponse::Markdown { submission: Some(submission), .. } => {
                    println!("{}", markdown_text_feedback(submission));
                }
                ReviewResponse::Diff { submission: None, .. } | ReviewResponse::Markdown { submission: None, .. } => {}
            }
            Ok(())
        }
    }
}

fn write_capabilities(args: &CapabilitiesArgs) -> Result<(), AppError> {
    let capabilities = CapabilityResponse::default();
    match args.format {
        OutputFormat::Json => write_json(&capabilities),
        OutputFormat::Text => {
            let review_kinds = capabilities.review_kinds.iter().map(|kind| kind.as_str()).collect::<Vec<_>>().join(",");
            let uis = capabilities.uis.iter().map(|ui| ui.as_str()).collect::<Vec<_>>().join(",");
            println!(
                "protocol={} review_kinds={review_kinds} uis={uis} current_terminal_tui={}",
                capabilities.protocol_version, capabilities.current_terminal_tui
            );
            Ok(())
        }
    }
}

/// Writes exactly one compact JSON object followed by one newline.
fn write_json(value: &impl serde::Serialize) -> Result<(), AppError> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, value)?;
    stdout.write_all(b"\n")?;
    stdout.flush()?;
    Ok(())
}

fn exit_code(outcome: ReviewOutcome) -> ExitCode {
    match outcome {
        ReviewOutcome::Approved | ReviewOutcome::ChangesRequested => ExitCode::SUCCESS,
        ReviewOutcome::Cancelled => ExitCode::from(2),
        _ => ExitCode::FAILURE,
    }
}

fn markdown_text_feedback(submission: &MarkdownReviewSubmission) -> &str {
    match submission.decision {
        MarkdownReviewDecision::Approved => "I reviewed the Markdown document and approve it with no comments.",
        MarkdownReviewDecision::ChangesRequested => &submission.formatted,
    }
}

fn text_feedback(submission: &ReviewSubmission) -> &str {
    if submission.comments.is_empty() {
        "I reviewed the working tree diff and approve it with no comments."
    } else {
        &submission.formatted
    }
}

#[derive(Debug, Error)]
enum AppError {
    #[error(transparent)]
    Server(#[from] clankerdiff_server::ServerError),
    #[error(transparent)]
    Client(#[from] clankerdiff_client::ClientError),
    #[cfg(not(feature = "desktop"))]
    #[error("desktop UI is disabled in this build")]
    DesktopDisabled,
    #[error(transparent)]
    Git(#[from] clankerdiff_git::GitError),
    #[error("Markdown input path is a directory: {0}")]
    MarkdownDirectory(String),
    #[error("Markdown input is not valid UTF-8: {0}")]
    InvalidMarkdownUtf8(std::str::Utf8Error),
    #[error("Markdown from stdin cannot use the TUI; use a temporary file so stdin remains interactive")]
    MarkdownStdinTui,
    #[error("could not read or write review data: {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Tui(#[from] tui::TuiError),
    #[error(transparent)]
    Session(#[from] session::SessionError),
    #[error("could not serialize review output: {0}")]
    Serialize(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use crate::{markdown_text_feedback, text_feedback};
    use clankerdiff_core::Review;
    use clankerdiff_markdown::{MarkdownReview, MarkdownReviewDecision};

    #[test]
    fn markdown_decisions_have_explicit_text() {
        let approved = MarkdownReview::default().try_submission(MarkdownReviewDecision::Approved).unwrap();
        assert!(markdown_text_feedback(&approved).contains("approve"));
        let changes = MarkdownReview::default().try_submission(MarkdownReviewDecision::ChangesRequested).unwrap();
        assert_eq!(markdown_text_feedback(&changes), "Changes requested, but no inline comments were provided.");
    }

    #[test]
    fn empty_review_is_an_approval() {
        let submission = Review::default().submission();
        assert_eq!(text_feedback(&submission), "I reviewed the working tree diff and approve it with no comments.");
    }
}
