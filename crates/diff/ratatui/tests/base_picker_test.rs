use clankerdiff_core::{BaseSelection, DiffReviewEvent, testing::DocumentBuilder};
use clankerdiff_ratatui::{
    InputOutcome, InteractionPhase, KeyCode,
    testing::{ReviewHarness, key},
};
use std::error::Error;

#[test]
fn enter_chooses_the_current_pin_or_the_typed_ref() {
    let document = DocumentBuilder::stale_review().pinned_to("agent/old").build();
    for (query, expected) in [("", "agent/old"), ("v1.2", "v1.2")] {
        let mut harness = ReviewHarness::new(document.clone(), 80, 24);
        harness.press(KeyCode::Char('B'));
        harness.type_text(query);
        let selected = DiffReviewEvent::SetBase(BaseSelection::Ref(expected.into()));
        assert_eq!(harness.input(key(KeyCode::Enter)), InputOutcome::Emitted(selected));
        assert_eq!(harness.state().interaction_phase(), InteractionPhase::Browse);
    }
}

#[test]
fn the_toolbar_opens_the_picker_and_rows_choose_their_base() -> Result<(), Box<dyn Error>> {
    let mut harness = ReviewHarness::new(DocumentBuilder::stale_review().build(), 140, 30);
    harness.draw();
    harness.click("⎇ 3f2a9c1")?;
    harness.draw();
    let outcome = harness.click("agent/old")?;
    assert_eq!(outcome, InputOutcome::Emitted(DiffReviewEvent::SetBase(BaseSelection::Ref("agent/old".to_owned()))));

    harness.press(KeyCode::Char('B'));
    harness.press(KeyCode::Esc);
    assert_eq!(harness.state().interaction_phase(), InteractionPhase::Browse);
    Ok(())
}
