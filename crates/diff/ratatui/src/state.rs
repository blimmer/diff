use crate::{
    DiffReviewCommand, InteractionPhase, KeyBinding, NavigationPane, ReviewOptions, ThemeChoice,
    default_diff_keybindings,
    palette::Choice,
    patch_layout::{PatchContentLayout, PatchVisualLayout},
    render::{FILE_CHEVRON_WIDTH, GAP_EXPAND_WIDTH},
    text::{FitOptions, FitPosition},
    theme_picker::ThemePicker,
};
use clankerdiff_client::{ClientState, ConnectionState};
use clankerdiff_core::{
    CommitPicker, DiffDocument, DiffPresentation, DiffScope, DiffSide, FileStatus, FileTree, Layout, Lookup,
    RepositoryAction, RevealAmount, Review, ReviewCapabilities, ReviewSession, ReviewTarget, RowKind, SourceLocation,
    ViewMode, ViewportAnchor,
};
use clankerdiff_symbols::{DefinitionCard, DocumentSyntax, NameLookup, SymbolIndex};
use clankerdiff_ui_core::PickerState;
use clankerdiff_ui_core::ReviewTheme;
use ratatui::layout::{Position, Rect};
use std::{ops::Range, sync::Arc};

pub(crate) const SPLIT_BREAKPOINT: u16 = 96;

pub use clankerdiff_core::FocusPane;

/// Current host-provided document state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffReviewStatus {
    /// A host is loading a snapshot.
    Loading,
    /// A document is ready for review.
    Ready,
    /// Loading failed with a host-provided message.
    Error(String),
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HitLayout {
    pub drawer: Rect,
    pub drawer_stage_column: Option<u16>,
    pub patch: Rect,
    pub card: Option<Rect>,
    pub overlay: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Hit {
    pub area: Rect,
    pub command: DiffReviewCommand,
    pub tooltip: String,
}

impl Hit {
    pub(crate) fn new(area: Rect, command: DiffReviewCommand, tooltip: impl Into<String>) -> Self {
        Self { area, command, tooltip: tooltip.into() }
    }
}

#[derive(Debug, Default)]
pub(crate) struct PatchHits {
    pub rows: Vec<(u16, usize)>,
    pub code_cells: Vec<CodeCell>,
}

impl PatchHits {
    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.code_cells.clear();
    }

    pub(crate) fn replace_row(&mut self, y: u16, row: usize) {
        self.rows.retain(|(screen_y, _)| *screen_y != y);
        self.code_cells.retain(|cell| cell.area.y != y);
        self.rows.push((y, row));
    }

    pub(crate) fn row_at(&self, y: u16) -> Option<usize> {
        self.rows.iter().find_map(|(screen_y, row)| (*screen_y == y).then_some(*row))
    }
}

#[derive(Debug)]
pub(crate) struct CodeCell {
    pub area: Rect,
    pub gutter: Rect,
    pub row: usize,
    pub side: DiffSide,
    pub commentable: bool,
    pub location: SourceLocation,
    pub text: Arc<str>,
    pub fit: FitOptions<'static>,
    pub from: FitPosition,
}

#[derive(Debug, Clone, Copy, Default)]
enum DrawerFollow {
    #[default]
    Pending,
    Settled,
}

#[derive(Debug)]
pub(crate) enum RepositoryPrompt {
    Commit { message: String },
    Discard { path: clankerdiff_core::RepoPath, status: FileStatus },
}

#[derive(Debug)]
pub(crate) enum Overlay {
    Commands(PickerState<Choice>),
    Commits(CommitPicker),
    Bases(PickerState<Choice>),
    Themes(Box<ThemePicker>),
    Repository(RepositoryPrompt),
}

impl Overlay {
    pub(crate) const fn phase(&self) -> InteractionPhase {
        match self {
            Self::Commands(_) => InteractionPhase::Help,
            Self::Commits(_) => InteractionPhase::CommitPicker,
            Self::Bases(_) => InteractionPhase::BasePicker,
            Self::Themes(_) => InteractionPhase::ThemePicker,
            Self::Repository(_) => InteractionPhase::RepositoryPrompt,
        }
    }
}

/// Status of the most recent repository mutation requested by the UI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RepositoryOperationStatus {
    #[default]
    Idle,
    Pending,
    Error(String),
}

type ContentKey = (u64, u16, bool, u16, Range<usize>);

#[derive(Debug)]
struct PatchLayout {
    annotations: u64,
    layout: Arc<PatchVisualLayout>,
}

#[derive(Debug)]
struct DiffViewportBookmark {
    scroll: usize,
    anchor: ViewportAnchor,
    segment: usize,
}

#[derive(Debug, Clone, Copy)]
enum PendingScroll {
    Follow,
    Jump(usize),
}

/// Persistent state for [`crate::DiffReviewWidget`].
#[derive(Debug)]
pub struct DiffReviewState {
    pub(crate) session: ReviewSession,
    pub(crate) options: ReviewOptions,
    pub(crate) capabilities: ReviewCapabilities,
    pub(crate) keybindings: Vec<KeyBinding<DiffReviewCommand>>,
    pub(crate) theme_choices: Arc<[ThemeChoice]>,
    pub(crate) theme: ReviewTheme,
    pub(crate) syntax: DocumentSyntax,
    pub(crate) status: DiffReviewStatus,
    pub(crate) focus: FocusPane,
    pub(crate) drawer: FileTree,
    pub(crate) drawer_scroll: usize,
    pub(crate) drawer_height: usize,
    drawer_follow: DrawerFollow,
    pub(crate) scroll: usize,
    pub(crate) last_height: usize,
    pub(crate) presentation_width: u16,
    patch_content: Option<(ContentKey, Arc<PatchContentLayout>)>,
    patch_layout: Option<PatchLayout>,
    diff_viewport: Option<DiffViewportBookmark>,
    pending_scroll: Option<PendingScroll>,
    followed_file: Option<usize>,
    pub(crate) overlay: Option<Overlay>,
    pub(crate) names: NameLookup,
    pub(crate) links_visible: bool,
    pub(crate) repository_status: RepositoryOperationStatus,
    pub(crate) background_error: Option<String>,
    deferred_document: Option<Arc<DiffDocument>>,
    pub(crate) hit_layout: HitLayout,
    pub(crate) patch_hits: PatchHits,
    pub(crate) hits: Vec<Hit>,
    pub(crate) pointer: Option<Position>,
    pub(crate) sidebar_hidden: bool,
    pub(crate) cursor_position: Option<Position>,
    pub(crate) dirty: bool,
}

impl DiffReviewState {
    /// Creates ready state from an immutable document snapshot.
    #[must_use]
    pub fn new(document: Arc<DiffDocument>) -> Self {
        Self::with_theme(document, ReviewTheme::default())
    }

    /// Creates ready state with a shared neutral theme.
    #[must_use]
    pub fn with_theme(document: Arc<DiffDocument>, theme: ReviewTheme) -> Self {
        let mut drawer = FileTree::new(&document);
        let session = ReviewSession::new(document);
        drawer.reveal_file(session.selected_file().unwrap_or(0));
        let mut state = Self {
            session,
            options: ReviewOptions::default(),
            capabilities: ReviewCapabilities::default(),
            keybindings: default_diff_keybindings(),
            theme_choices: Arc::from([]),
            theme,
            syntax: DocumentSyntax::default(),
            status: DiffReviewStatus::Ready,
            focus: FocusPane::Files,
            drawer,
            drawer_scroll: 0,
            drawer_height: 1,
            drawer_follow: DrawerFollow::Pending,
            scroll: 0,
            last_height: 0,
            presentation_width: 0,
            patch_content: None,
            patch_layout: None,
            diff_viewport: None,
            pending_scroll: Some(PendingScroll::Follow),
            followed_file: None,
            overlay: None,
            names: NameLookup::default(),
            links_visible: false,
            repository_status: RepositoryOperationStatus::Idle,
            background_error: None,
            deferred_document: None,
            hit_layout: HitLayout::default(),
            patch_hits: PatchHits::default(),
            hits: Vec::new(),
            pointer: None,
            sidebar_hidden: false,
            cursor_position: None,
            dirty: true,
        };
        state.scroll_to_selected_file();
        state
    }

    /// Creates loading state with an empty placeholder document.
    #[must_use]
    pub fn loading() -> Self {
        let mut state = Self::new(Arc::new(DiffDocument::empty()));
        state.status = DiffReviewStatus::Loading;
        state
    }

    #[must_use]
    pub const fn session(&self) -> &ReviewSession {
        &self.session
    }

    pub const fn session_mut(&mut self) -> &mut ReviewSession {
        &mut self.session
    }

    #[must_use]
    pub const fn scope(&self) -> DiffScope {
        self.session.scope()
    }

    #[must_use]
    pub fn target(&self) -> &ReviewTarget {
        self.session.target()
    }

    /// Returns the current immutable snapshot.
    #[must_use]
    pub const fn document(&self) -> &Arc<DiffDocument> {
        self.session.document()
    }

    /// Returns the structured review.
    #[must_use]
    pub fn review(&self) -> &Review {
        self.session.review()
    }

    /// Returns mutable review access for host-driven operations.
    pub fn review_mut(&mut self) -> &mut Review {
        self.session.review_mut()
    }

    #[must_use]
    pub const fn presentation(&self) -> &DiffPresentation {
        self.session.presentation()
    }

    #[must_use]
    pub const fn definition_card(&self) -> Option<&DefinitionCard> {
        self.names.card()
    }

    pub(crate) fn close_overlay(&mut self, phase: InteractionPhase) -> Option<Overlay> {
        self.overlay.take_if(|overlay| overlay.phase() == phase)
    }

    pub(crate) fn hit_at(&self, position: Position) -> Option<&Hit> {
        self.hits.iter().rev().find(|hit| hit.area.contains(position))
    }

    pub(crate) fn toggle_sidebar(&mut self) {
        self.sidebar_hidden.toggle();
        if self.sidebar_hidden {
            self.focus = FocusPane::Diff;
        }
        self.hit_layout = HitLayout::default();
        self.request_follow();
    }

    pub fn take_lookups(&mut self) -> Vec<Lookup> {
        self.names.take_lookups()
    }

    pub(crate) fn symbols(&mut self) -> Arc<SymbolIndex> {
        self.syntax.sync(self.session.presentation().document());
        self.syntax.symbols()
    }

    /// Returns the current load status.
    #[must_use]
    pub const fn status(&self) -> &DiffReviewStatus {
        &self.status
    }

    /// Returns the focused pane.
    #[must_use]
    pub const fn focus(&self) -> FocusPane {
        self.focus
    }

    /// Returns the selected file index, when the document has files.
    #[must_use]
    pub fn selected_file(&self) -> Option<usize> {
        self.session.selected_file()
    }

    /// Returns the selected presentation-row index, when rows exist.
    #[must_use]
    pub fn selected_row(&self) -> Option<usize> {
        self.session.selected_row()
    }

    #[must_use]
    pub const fn selected_side(&self) -> DiffSide {
        self.session.selected_side()
    }

    /// Returns the active renderer-neutral theme.
    #[must_use]
    pub const fn theme(&self) -> &ReviewTheme {
        &self.theme
    }

    /// Returns the first visible rendered-row index in the continuous diff.
    #[must_use]
    pub const fn scroll_offset(&self) -> usize {
        self.scroll
    }

    /// Returns the file whose section is at the top of the diff viewport.
    #[must_use]
    pub fn active_file(&mut self) -> Option<usize> {
        let source = self.patch_visual_layout()?.row(self.scroll)?.source();
        Some(self.presentation().row(source)?.file_index)
    }

    /// Returns whether anything since the last frame changed what a redraw
    /// would show.
    ///
    /// Hosts may skip drawing [`crate::DiffReviewWidget`] while this is false,
    /// which keeps pointer motion in a terminal reporting all mouse movement
    /// from costing a frame each. Rendering the widget clears it.
    #[must_use]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Marks the state as needing a redraw, for changes the widget cannot
    /// observe on its own, such as a terminal resize.
    pub const fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Returns the requested view mode.
    #[must_use]
    pub const fn view_mode(&self) -> ViewMode {
        self.session.view_mode()
    }

    #[must_use]
    pub const fn layout(&self) -> Layout {
        self.session.layout()
    }

    /// Returns the terminal cursor position for an active comment draft.
    ///
    /// Hosts may pass this to `Frame::set_cursor_position` after rendering.
    #[must_use]
    pub const fn cursor_position(&self) -> Option<Position> {
        self.cursor_position
    }

    /// Replaces the complete document while retaining and reconciling review comments.
    pub fn set_document(&mut self, document: Arc<DiffDocument>) {
        if self.interaction_phase() == InteractionPhase::Browse {
            self.install_document(document);
        } else {
            self.deferred_document = Some(document);
        }
    }

    pub(crate) fn install_deferred(&mut self) {
        if self.interaction_phase() != InteractionPhase::Browse {
            return;
        }
        if let Some(document) = self.deferred_document.take() {
            self.install_document(document);
        }
    }

    fn install_document(&mut self, document: Arc<DiffDocument>) {
        let bookmark = matches!(self.status, DiffReviewStatus::Ready).then(|| self.viewport_bookmark()).flatten();
        self.session.set_document(document);
        self.names.document_changed(&mut self.session, self.capabilities.lookups);
        self.status = DiffReviewStatus::Ready;
        self.cursor_position = None;
        self.mark_dirty();
        let document = self.document().clone();
        self.drawer.rebuild(&document);
        if self.drawer.selected().is_none() {
            self.drawer.reveal_file(self.session.selected_file().unwrap_or(0));
        }
        self.follow_drawer_selection();
        match bookmark {
            Some(bookmark) => self.restore_viewport(&bookmark),
            None => self.request_follow(),
        }
    }

    /// Marks the state as waiting for a host snapshot.
    pub fn set_loading(&mut self) {
        self.status = DiffReviewStatus::Loading;
        self.deferred_document = None;
        self.session.cancel_draft();
        self.cursor_position = None;
        self.mark_dirty();
    }

    /// Shows a host-provided loading error.
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.status = DiffReviewStatus::Error(message.into());
        self.deferred_document = None;
        self.session.cancel_draft();
        self.cursor_position = None;
        self.mark_dirty();
    }

    /// Marks a repository mutation as in flight while retaining the current snapshot.
    pub fn set_repository_pending(&mut self) {
        self.repository_status = RepositoryOperationStatus::Pending;
        self.close_overlay(InteractionPhase::RepositoryPrompt);
        self.mark_dirty();
    }

    /// Clears a pending repository mutation without replacing the snapshot.
    pub fn clear_repository_pending(&mut self) {
        self.repository_status = RepositoryOperationStatus::Idle;
        self.mark_dirty();
    }

    /// Shows a repository mutation error while retaining the current snapshot.
    pub fn set_repository_error(&mut self, message: impl Into<String>) {
        self.repository_status = RepositoryOperationStatus::Error(message.into());
        self.close_overlay(InteractionPhase::RepositoryPrompt);
        self.mark_dirty();
    }

    /// Reconciles background refresh health independently of command completion.
    pub fn set_background_error(&mut self, message: Option<String>) {
        if self.background_error != message {
            self.background_error = message;
            self.mark_dirty();
        }
    }

    pub fn apply_client_state(&mut self, client: &ClientState, installed: &mut Option<Arc<DiffDocument>>) {
        self.set_capabilities(client.capabilities);
        if let Some(snapshot) = client.snapshot_if_changed(installed) {
            self.set_document(Arc::clone(snapshot));
        }
        match client.status() {
            Some(error) if client.snapshot.is_none() && matches!(client.connection, ConnectionState::Failed(_)) => {
                self.set_error(error);
            }
            status => self.set_background_error(status),
        }
    }

    /// Whether a host command is still in flight.
    #[must_use]
    pub fn repository_pending(&self) -> bool {
        matches!(self.repository_status, RepositoryOperationStatus::Pending)
    }

    /// The command error, or otherwise the current background refresh failure.
    #[must_use]
    pub fn repository_error(&self) -> Option<&str> {
        match &self.repository_status {
            RepositoryOperationStatus::Error(message) => Some(message),
            _ => self.background_error.as_deref(),
        }
    }

    pub(crate) fn toggle_stage_action(&self) -> Option<RepositoryAction> {
        let path = &self.drawer.selected()?.path;
        self.drawer.toggle_stage_action(self.document(), path)
    }

    pub(crate) fn begin_commit(&mut self) {
        self.overlay = Some(Overlay::Repository(RepositoryPrompt::Commit { message: String::new() }));
    }

    pub(crate) fn begin_discard(&mut self) {
        let Some(file) = self.selected_file().and_then(|index| self.document().files.get(index)) else {
            return;
        };
        let prompt = RepositoryPrompt::Discard { path: file.path.clone(), status: file.status };
        self.overlay = Some(Overlay::Repository(prompt));
    }

    pub fn set_theme(&mut self, theme: ReviewTheme) {
        self.close_overlay(InteractionPhase::ThemePicker);
        self.apply_theme(theme);
    }

    pub(crate) fn apply_theme(&mut self, theme: ReviewTheme) {
        self.theme = theme;
        self.mark_dirty();
    }

    #[must_use]
    pub const fn options(&self) -> &ReviewOptions {
        &self.options
    }

    #[must_use]
    pub fn keybindings(&self) -> &[KeyBinding<DiffReviewCommand>] {
        &self.keybindings
    }

    pub fn set_keybindings(&mut self, bindings: impl Into<Vec<KeyBinding<DiffReviewCommand>>>) {
        self.keybindings = bindings.into();
        self.mark_dirty();
    }

    pub fn set_options(&mut self, options: ReviewOptions) {
        if matches!(options.navigation, NavigationPane::Hidden | NavigationPane::Width(0)) {
            self.focus = FocusPane::Diff;
        }
        self.options = options;
        self.hit_layout = HitLayout::default();
        self.request_follow();
    }

    #[must_use]
    pub fn theme_choices(&self) -> &[ThemeChoice] {
        &self.theme_choices
    }

    pub fn set_theme_choices(&mut self, themes: impl Into<Arc<[ThemeChoice]>>) {
        if let Some(Overlay::Themes(picker)) = self.close_overlay(InteractionPhase::ThemePicker) {
            self.set_theme(picker.cancel());
        }
        self.theme_choices = themes.into();
        self.mark_dirty();
    }

    pub(crate) fn select_file(&mut self, index: usize) -> bool {
        if !self.session.select_file(index) {
            return false;
        }
        self.drawer.reveal_file(index);
        self.follow_drawer_selection();
        self.scroll_to_selected_file();
        true
    }

    pub fn reveal_selected_gap(&mut self, amount: RevealAmount) -> bool {
        let previous = (self.session.selected_file_range(), self.session.selected_row(), self.session.selected_side());
        self.session.expand_selected(amount);
        let changed =
            previous != (self.session.selected_file_range(), self.session.selected_row(), self.session.selected_side());
        if changed {
            self.request_follow();
        }
        changed
    }

    pub fn toggle_source_view(&mut self) -> bool {
        let entering = self.session.source_view().is_none();
        let bookmark = entering.then(|| self.viewport_bookmark()).flatten();
        if !self.session.toggle_source_view() {
            return false;
        }
        if entering {
            self.diff_viewport = bookmark;
            self.scroll = 0;
            self.request_follow();
        } else if let Some(bookmark) = self.diff_viewport.take() {
            self.restore_viewport(&bookmark);
        }
        true
    }

    fn viewport_bookmark(&mut self) -> Option<DiffViewportBookmark> {
        let layout = self.patch_visual_layout()?;
        let index = layout.row(self.scroll)?.source();
        Some(DiffViewportBookmark {
            scroll: self.scroll,
            anchor: ViewportAnchor::capture(self.presentation(), index)?,
            segment: layout.focused_visual_row(index, false).map_or(0, |first| self.scroll.saturating_sub(first)),
        })
    }

    fn restore_viewport(&mut self, bookmark: &DiffViewportBookmark) {
        self.pending_scroll = None;
        self.mark_dirty();
        let Some(layout) = self.patch_visual_layout() else {
            return;
        };
        let target = bookmark
            .anchor
            .resolve(self.presentation(), self.session.visible_range())
            .and_then(|row| layout.focused_visual_row(row, false))
            .map(|first| first.saturating_add(bookmark.segment));
        self.scroll = target.unwrap_or(bookmark.scroll).min(layout.len().saturating_sub(self.last_height));
    }

    pub(crate) fn change_layout(&mut self, change: impl FnOnce(&mut Self) -> bool) -> bool {
        let bookmark = self.viewport_bookmark();
        let changed = change(self);
        if changed {
            match bookmark {
                Some(bookmark) => self.restore_viewport(&bookmark),
                None => self.request_follow(),
            }
        }
        changed
    }

    pub fn toggle_full_file(&mut self) -> bool {
        self.change_layout(|state| state.session.toggle_full_file())
    }

    pub fn toggle_file_collapsed(&mut self, index: usize) -> bool {
        self.change_layout(|state| state.session.toggle_file_collapsed(Some(index)))
    }

    pub fn toggle_all_files_collapsed(&mut self) -> bool {
        self.change_layout(|state| state.session.toggle_all_files_collapsed())
    }

    /// Selects automatic, unified, or split presentation.
    pub fn set_view_mode(&mut self, mode: ViewMode) {
        self.change_layout(|state| state.session.set_view_mode(mode));
    }

    /// Clears all queued comments and any active draft.
    pub fn clear_review(&mut self) {
        self.session.clear_review();
        self.cursor_position = None;
        self.mark_dirty();
    }

    pub(crate) fn ensure_presentation(&mut self, width: u16) {
        if self.presentation_width == width {
            return;
        }
        self.change_layout(|state| {
            state.presentation_width = width;
            state.session.set_split_when_auto(width >= SPLIT_BREAKPOINT);
            true
        });
    }

    pub(crate) fn scroll_to_selected_file(&mut self) {
        if let Some(file) = self.session.selected_file() {
            self.request_scroll(PendingScroll::Jump(file));
        }
    }

    pub(crate) fn move_drawer_entry(&mut self, delta: isize) {
        let file = self.drawer.move_selection(delta).and_then(|entry| entry.file);
        self.open_drawer_file(file);
    }

    pub(crate) fn select_drawer_entry(&mut self, position: usize) {
        if let Some(entry) = self.drawer.select(position) {
            let file = entry.file;
            self.open_drawer_file(file);
        }
    }

    fn open_drawer_file(&mut self, file: Option<usize>) {
        if let Some(file) = file
            && self.session.select_file(file)
        {
            self.scroll_to_selected_file();
        }
        self.follow_drawer_selection();
    }

    /// Expands the selected directory, or selects the current file. Returns
    /// whether the selected entry was a directory.
    pub(crate) fn expand_or_open_drawer_entry(&mut self) -> bool {
        match self.drawer.selected().cloned() {
            Some(entry) if entry.directory => {
                self.set_drawer_expanded(&entry.path, true);
                true
            }
            Some(entry) => {
                self.open_drawer_file(entry.file);
                false
            }
            None => false,
        }
    }

    pub(crate) fn collapse_drawer_entry(&mut self) {
        if let Some(entry) = self.drawer.selected().cloned()
            && entry.directory
        {
            self.set_drawer_expanded(&entry.path, false);
        }
    }

    fn set_drawer_expanded(&mut self, path: &str, expanded: bool) {
        self.drawer.set_expanded(path, expanded);
        self.follow_drawer_selection();
        self.mark_dirty();
    }

    pub(crate) fn follow_active_file(&mut self) {
        let active = self.active_file();
        if active == self.followed_file {
            return;
        }
        self.followed_file = active;
        if let Some(file) = active {
            self.drawer.follow_file(file);
            self.follow_drawer_selection();
        }
    }

    fn follow_drawer_selection(&mut self) {
        self.drawer_follow = DrawerFollow::Pending;
        let selected = self.drawer.selected_position().unwrap_or(0);
        if selected < self.drawer_scroll {
            self.drawer_scroll = selected;
        } else if selected >= self.drawer_scroll.saturating_add(self.drawer_height) {
            self.drawer_scroll = selected.saturating_sub(self.drawer_height.saturating_sub(1));
        }
    }

    pub(crate) fn take_drawer_follow_request(&mut self) -> bool {
        matches!(std::mem::replace(&mut self.drawer_follow, DrawerFollow::Settled), DrawerFollow::Pending)
    }

    pub(crate) fn move_row(&mut self, delta: isize) {
        if self.session.move_row(delta) {
            self.request_follow();
        }
    }

    pub(crate) fn select_boundary(&mut self, end: bool) {
        self.session.select_boundary(end);
        self.request_follow();
    }

    /// Scrolls the patch viewport without moving the selection. The selection
    /// may leave the viewport; the next selection move brings it back.
    pub(crate) fn scroll_patch(&mut self, delta: isize) {
        let Some(layout) = self.patch_visual_layout() else {
            return;
        };
        if layout.is_empty() {
            return;
        }
        let target = if delta.is_negative() {
            self.scroll.saturating_sub(delta.unsigned_abs())
        } else {
            self.scroll.saturating_add(delta.unsigned_abs())
        };
        let clamped = target.min(layout.len().saturating_sub(self.last_height.max(1)));
        self.pending_scroll = None;
        if clamped != self.scroll {
            self.scroll = clamped;
            self.mark_dirty();
        }
    }

    /// Scrolls the file drawer without moving the selected file.
    pub(crate) fn scroll_drawer(&mut self, delta: isize) {
        let last = self.drawer.entries().len().saturating_sub(self.drawer_height);
        let target = if delta.is_negative() {
            self.drawer_scroll.saturating_sub(delta.unsigned_abs())
        } else {
            self.drawer_scroll.saturating_add(delta.unsigned_abs())
        };
        let clamped = target.min(last);
        self.drawer_follow = DrawerFollow::Settled;
        if clamped != self.drawer_scroll {
            self.drawer_scroll = clamped;
            self.mark_dirty();
        }
    }

    pub(crate) fn page(&mut self, delta: isize) {
        let height = isize::try_from(self.last_height.max(1)).unwrap_or(isize::MAX);
        self.scroll_patch(delta.saturating_mul(height));
    }

    /// Brings the selection back into view against the height the last frame
    /// measured, and asks the next frame to redo it once it knows its own.
    /// Before any frame has drawn there is no height to work from, so the
    /// request only carries over.
    pub(crate) fn request_follow(&mut self) {
        self.request_scroll(PendingScroll::Follow);
    }

    fn request_scroll(&mut self, scroll: PendingScroll) {
        self.pending_scroll = Some(scroll);
        self.mark_dirty();
        self.apply_scroll(scroll);
    }

    pub(crate) fn apply_pending_scroll(&mut self) {
        if let Some(scroll) = self.pending_scroll.take() {
            self.apply_scroll(scroll);
        }
    }

    fn apply_scroll(&mut self, scroll: PendingScroll) {
        match scroll {
            PendingScroll::Follow => self.follow_selection(),
            PendingScroll::Jump(file) => {
                if let Some(layout) = self.patch_visual_layout()
                    && let Some(start) = self.presentation().file_range(file)
                    && let Some(row) = layout.focused_visual_row(start.start, false)
                {
                    self.scroll = row.min(layout.len().saturating_sub(self.last_height.max(1)));
                }
            }
        }
    }

    fn follow_selection(&mut self) {
        if self.last_height == 0 {
            return;
        }
        let Some(selected) = self.session.selected_row() else {
            return;
        };
        let draft = self.session.draft().is_some();
        let Some(layout) = self.patch_visual_layout() else {
            return;
        };
        let Some(target) = layout.focused_visual_row(selected, draft) else {
            return;
        };
        let height = self.last_height.max(1);
        let top = target.saturating_sub(usize::from(height > 1));
        if top < self.scroll {
            self.scroll = top;
        } else if target >= self.scroll.saturating_add(height) {
            self.scroll = target.saturating_sub(height.saturating_sub(1));
        }
        self.scroll = self.scroll.min(layout.len().saturating_sub(height));
    }

    pub(crate) fn patch_visual_layout(&mut self) -> Option<Arc<PatchVisualLayout>> {
        self.session.selected_file()?;
        let key = (
            self.session.projection_revision(),
            self.presentation_width,
            self.layout().is_split(),
            self.options.tab_width,
            self.session.visible_range(),
        );
        let content = match &self.patch_content {
            Some((measured, content)) if *measured == key => Arc::clone(content),
            _ => {
                let content = PatchContentLayout::new(self.session.presentation(), key.4.clone(), key.1, key.3);
                Arc::clone(&self.patch_content.insert((key, Arc::new(content))).1)
            }
        };
        let annotations = self.session.annotations_revision();
        let current = self.patch_layout.as_ref().is_some_and(|layout| {
            std::ptr::eq(layout.layout.content(), Arc::as_ptr(&content)) && layout.annotations == annotations
        });
        if !current {
            let layout = Arc::new(PatchVisualLayout::new(&self.session, content, self.presentation_width));
            self.patch_layout = Some(PatchLayout { annotations, layout });
        }
        self.patch_layout.as_ref().map(|layout| Arc::clone(&layout.layout))
    }

    pub(crate) fn comment_at(&mut self, position: Position) -> bool {
        let Some((row, side)) = self
            .patch_hits
            .code_cells
            .iter()
            .find(|cell| cell.commentable && cell.gutter.contains(position))
            .map(|cell| (cell.row, cell.side))
        else {
            return false;
        };
        if !self.session.select_row(row) {
            return false;
        }
        self.session.set_selected_side(side);
        self.pending_scroll = None;
        self.mark_dirty();
        true
    }

    pub(crate) fn select_clicked_row(&mut self, position: Position) -> bool {
        let clicked = self.patch_hits.row_at(position.y);
        if let Some(row) =
            clicked.and_then(|index| self.presentation().row(index)).filter(|row| row.kind == RowKind::FileHeader)
        {
            let file = row.file_index;
            if position.x < self.hit_layout.patch.x.saturating_add(FILE_CHEVRON_WIDTH)
                && self.session.source_view().is_none()
            {
                self.toggle_file_collapsed(file);
                return false;
            }
            return self.select_file(file);
        }
        if let Some(index) = clicked
            && self.session.select_row(index)
        {
            if let Some(side) =
                self.patch_hits.code_cells.iter().find(|cell| cell.area.contains(position)).map(|cell| cell.side)
            {
                self.session.set_selected_side(side);
            }
            if self.session.presentation().gap_info(index).is_some() {
                if position.x < self.hit_layout.patch.x.saturating_add(GAP_EXPAND_WIDTH) {
                    self.reveal_selected_gap(RevealAmount::Step);
                } else {
                    self.mark_dirty();
                }
            } else {
                self.mark_dirty();
                self.pending_scroll = None;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clankerdiff_core::FileDiff;
    use clankerdiff_ui_core::ThemeId;

    #[test]
    fn new_uses_the_default_sage_theme() {
        let state = DiffReviewState::new(Arc::new(DiffDocument::empty()));
        assert_eq!(state.theme.id(), &ThemeId::Sage);
    }

    #[test]
    fn comments_above_selection_count_toward_viewport_height() {
        let document = Arc::new(DiffDocument {
            repo_root: "/repo".into(),
            files: vec![FileDiff::from_texts("a.rs", "a\nb\nc\n", "A\nB\nC\n").unwrap()],
            ..DiffDocument::default()
        });
        let mut state = DiffReviewState::new(document);
        state.last_height = 3;
        let anchor = state.session.selected_anchor().unwrap();
        state.session.review_mut().add_comment(anchor, "note");
        state.move_row(2);
        state.follow_selection();
        assert!(state.scroll > 0);
    }
}
