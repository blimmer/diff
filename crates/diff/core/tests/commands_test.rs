use clankerdiff_core::{
    BaseSelection, CommandContext, DiffReviewCommand, DiffScope, FocusPane, InteractionPhase, RepositoryAction,
    ReviewCapabilities, ReviewCommand,
};

#[test]
fn repository_commands_require_capabilities_and_browse_mode() {
    for context in [
        CommandContext { repository_pending: true, ..CommandContext::default() },
        CommandContext {
            capabilities: ReviewCapabilities { repository: false, ..ReviewCapabilities::default() },
            ..CommandContext::default()
        },
        CommandContext { phase: InteractionPhase::Help, ..CommandContext::default() },
        CommandContext { phase: InteractionPhase::Draft, ..CommandContext::default() },
        CommandContext { phase: InteractionPhase::RepositoryPrompt, ..CommandContext::default() },
        CommandContext { phase: InteractionPhase::ThemePicker, ..CommandContext::default() },
    ] {
        for command in [
            DiffReviewCommand::StageAll,
            DiffReviewCommand::BeginCommit,
            DiffReviewCommand::RepositoryAction(RepositoryAction::UnstageAll),
        ] {
            assert!(!command.enabled(&context));
        }
        assert!(ReviewCommand::Cancel.enabled(&context));
    }
}

#[test]
fn loading_blocks_review_mutations_but_allows_refresh_and_scope_changes() {
    let context = CommandContext { document_ready: false, ..CommandContext::default() };
    assert!(!ReviewCommand::BeginComment.enabled(&context));
    assert!(!DiffReviewCommand::SubmitReview.enabled(&context));
    for command in [
        DiffReviewCommand::Refresh,
        DiffReviewCommand::CycleScope,
        DiffReviewCommand::SetScope(DiffScope::Staged),
        DiffReviewCommand::StepTarget(1),
    ] {
        assert!(command.enabled(&context));
    }
}

#[test]
fn host_capabilities_gate_each_host_intent() {
    let context = CommandContext { capabilities: ReviewCapabilities::NONE, ..CommandContext::default() };
    for command in [
        DiffReviewCommand::StageAll,
        DiffReviewCommand::Refresh,
        DiffReviewCommand::CycleScope,
        DiffReviewCommand::StepTarget(-1),
        DiffReviewCommand::SubmitReview,
        DiffReviewCommand::CopyReview,
    ] {
        assert!(!command.enabled(&context));
        assert!(command.enabled(&CommandContext::default()));
    }
}

#[test]
fn modal_commands_are_available_only_in_their_phase() {
    for (command, phase) in [
        (ReviewCommand::SubmitComment, InteractionPhase::Draft),
        (ReviewCommand::ScrollHelp(1), InteractionPhase::Help),
        (ReviewCommand::SelectTheme(0), InteractionPhase::ThemePicker),
        (ReviewCommand::MoveTheme(1), InteractionPhase::ThemePicker),
        (ReviewCommand::CommitTheme, InteractionPhase::ThemePicker),
    ] {
        assert!(!command.enabled(&CommandContext::default()));
        assert!(command.enabled(&CommandContext { phase, ..CommandContext::default() }));
    }
}

#[test]
fn unavailable_navigation_and_themes_do_not_disable_document_commands() {
    let context = CommandContext { navigation_available: false, ..CommandContext::default() };
    assert!(!DiffReviewCommand::ToggleFocus.enabled(&context));
    assert!(!DiffReviewCommand::Focus(FocusPane::Files).enabled(&context));
    assert!(DiffReviewCommand::Focus(FocusPane::Diff).enabled(&context));
    assert!(ReviewCommand::BeginComment.enabled(&context));
    assert!(!ReviewCommand::OpenThemePicker.enabled(&context));
    assert!(ReviewCommand::OpenThemePicker.enabled(&CommandContext { themes_available: true, ..context }));
}

#[test]
fn pickers_need_paging_and_own_the_keyboard_while_open() {
    use DiffReviewCommand as C;
    let browse = CommandContext::default();
    let move_by = C::MovePicker(1);
    for (phase, open, choose) in [
        (InteractionPhase::CommitPicker, C::OpenCommitPicker, C::GoToPage(0)),
        (InteractionPhase::BasePicker, C::OpenBasePicker, C::SetBase(BaseSelection::Auto)),
    ] {
        assert!(open.enabled(&browse) && choose.enabled(&browse) && !move_by.enabled(&browse));
        assert!(!open.enabled(&CommandContext { repository_pending: true, ..browse }));
        let active = CommandContext { phase, ..browse };
        assert!(move_by.enabled(&active) && choose.enabled(&active) && ReviewCommand::Cancel.enabled(&active));
        for blocked in [C::OpenCommitPicker, C::OpenBasePicker, C::StepTarget(1), C::StageAll] {
            assert!(!blocked.enabled(&active));
        }
        assert!(!choose.enabled(&CommandContext { repository_pending: true, ..active }));
        assert!(!choose.enabled(&CommandContext { capabilities: ReviewCapabilities::NONE, ..active }));
    }
}
