use crate::{
    BindingScope, DiffReviewCommand, DiffReviewEvent, DiffReviewState, InputOutcome, InteractionPhase, KeyBinding,
    KeyCode, KeyEvent, KeyModifiers, RatatuiTheme, ReviewCommand,
    interaction::is_plain_key,
    state::Overlay,
    ui::{Modal, ModalSize, render_picker, truncate_picker_text},
};
use clankerdiff_core::{CommandContext, CommitStack, base_options, join_key_labels, palette_commands};
use clankerdiff_ui_core::{PickerOption, PickerState};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use std::borrow::Borrow;
use unicode_width::UnicodeWidthStr;

const PAGE: isize = 8;

#[derive(Debug)]
pub(crate) struct Choice {
    title: Option<&'static str>,
    option: PickerOption,
    detail: String,
    command: DiffReviewCommand,
    current: bool,
    stale: bool,
}

impl Borrow<PickerOption> for Choice {
    fn borrow(&self) -> &PickerOption {
        &self.option
    }
}

fn bases(stack: &CommitStack, query: &str) -> Vec<Choice> {
    base_options(stack, query)
        .into_iter()
        .map(|row| Choice {
            option: PickerOption::new(row.name()),
            title: None,
            detail: row.detail,
            current: row.current,
            stale: row.stale,
            command: DiffReviewCommand::SetBase(row.selection),
        })
        .collect()
}

pub(crate) fn base_picker(stack: &CommitStack) -> PickerState<Choice> {
    let rows = bases(stack, "");
    let current = rows.iter().position(|row| row.current).unwrap_or_default();
    let mut picker = PickerState::new(rows).unfiltered();
    picker.highlight(current);
    picker
}

impl DiffReviewState {
    pub(crate) fn open_palette(&mut self) {
        let context = CommandContext { phase: InteractionPhase::Browse, ..self.command_context() };
        let rows = palette_commands(&context, &self.session)
            .map(|entry| Choice {
                title: Some(entry.title),
                detail: self.key_label(&entry.command).unwrap_or_default(),
                command: entry.command.clone(),
                option: PickerOption::new(format!("{} {}", entry.title, entry.section.title()))
                    .group(entry.section.title()),
                current: false,
                stale: false,
            })
            .collect();
        self.overlay = Some(Overlay::Commands(PickerState::new(rows)));
    }

    pub(crate) fn key_label(&self, command: &DiffReviewCommand) -> Option<String> {
        let navigation = self.command_context().navigation_available;
        let reachable = |binding: &&KeyBinding<DiffReviewCommand>| {
            &binding.command == command && (navigation || binding.scope != BindingScope::Navigation)
        };
        join_key_labels(self.keybindings.iter().filter(reachable).map(KeyBinding::key_label))
    }

    pub(crate) fn choose_search_entry(&mut self, command: DiffReviewCommand) -> InputOutcome<DiffReviewEvent> {
        if matches!(self.overlay, Some(Overlay::Commands(_))) {
            self.overlay = None;
            self.mark_dirty();
        }
        self.handle_command(command).or_consumed()
    }

    pub(crate) fn handle_search_key(&mut self, key: KeyEvent) -> InputOutcome<DiffReviewEvent> {
        let (picker, palette) = match &mut self.overlay {
            Some(Overlay::Commands(picker)) => (picker, true),
            Some(Overlay::Bases(picker)) => (picker, false),
            _ => return InputOutcome::Ignored,
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let step = match key.code {
            KeyCode::Esc => return self.handle_command(ReviewCommand::Cancel),
            KeyCode::Char('?') if palette && picker.query().is_empty() => {
                return self.handle_command(ReviewCommand::Cancel);
            }
            KeyCode::Enter => {
                let Some(i) = picker.highlighted() else { return InputOutcome::Consumed };
                let command = picker.options()[i].command.clone();
                return self.choose_search_entry(command);
            }
            KeyCode::Up => -1,
            KeyCode::Down => 1,
            KeyCode::Char('p' | 'k') if ctrl => -1,
            KeyCode::Char('n' | 'j') if ctrl => 1,
            KeyCode::PageUp if palette => -PAGE,
            KeyCode::PageDown if palette => PAGE,
            KeyCode::Backspace | KeyCode::Char(_) if key.code == KeyCode::Backspace || is_plain_key(key) => {
                let mut query = picker.query().to_owned();
                if let KeyCode::Char(c) = key.code {
                    query.push(c);
                } else {
                    query.pop();
                }
                if !palette && let Some(stack) = self.session.commits() {
                    picker.set_options(bases(stack, &query));
                }
                picker.set_query(query);
                0
            }
            _ => return InputOutcome::Consumed,
        };
        picker.move_by(step);
        self.mark_dirty();
        InputOutcome::Consumed
    }
}

pub(crate) fn render_palette(
    area: Rect,
    buffer: &mut Buffer,
    state: &mut DiffReviewState,
    theme: &RatatuiTheme,
) -> Option<Rect> {
    let (picker, title, hint) = match &state.overlay {
        Some(Overlay::Commands(picker)) => (picker, "Commands", "↑/↓ move · Enter run · Esc close"),
        Some(Overlay::Bases(picker)) => (picker, "Review base", "↑/↓ move · Enter set base · Esc close"),
        _ => return None,
    };
    let content = Modal::new(title, ModalSize::Wide, theme).hint(hint).render(area, buffer);
    let choices = picker.options();
    let list = render_picker(content, buffer, theme, picker, Some(picker.query()), state.pointer, |width| {
        choices.iter().map(|row| row.line(width, theme)).collect()
    });
    state.cursor_position = list.cursor;
    list.register(&mut state.hits, |i| (choices[i].command.clone(), choices[i].label()));
    Some(content)
}

impl Choice {
    fn label(&self) -> &str {
        self.title.unwrap_or(&self.option.text)
    }

    fn line(&self, width: usize, theme: &RatatuiTheme) -> Line<'static> {
        let prefix = if self.title.is_some() {
            " "
        } else if self.current {
            "✓ "
        } else {
            "  "
        };
        let detail_width = self.detail.width() + if self.stale { 3 } else { 1 };
        let label = if self.title.is_some() {
            self.label().to_owned()
        } else {
            truncate_picker_text(self.label(), width.saturating_sub(prefix.width() + detail_width + 1))
        };
        let gap = width.saturating_sub(prefix.width() + label.width() + detail_width);
        let mut spans =
            vec![Span::styled(prefix, Style::new().fg(theme.ui.accent)), Span::raw(label), Span::raw(" ".repeat(gap))];
        if self.stale {
            spans.push(Span::styled("● ", Style::new().fg(theme.ui.warning)));
        }
        spans.push(Span::styled(format!("{} ", self.detail), Style::new().fg(theme.ui.text_muted)));
        Line::from(spans)
    }
}
