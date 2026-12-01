#![cfg(feature = "test-support")]

use clankerdiff_core::{BaseOption, BaseSelection, base_options, testing::DocumentBuilder};
use std::error::Error;

#[test]
fn auto_and_candidate_rows_describe_the_stack_they_would_show() -> Result<(), Box<dyn Error>> {
    let document = DocumentBuilder::stale_review().build();
    let stack = document.commits.as_ref().ok_or("stack")?;
    let options = base_options(stack, "");
    let rows: Vec<_> = options.iter().map(|o| (o.name(), o.detail.as_str())).collect();
    assert_eq!(
        rows,
        [
            ("Auto", "3f2a9c1"),
            ("origin/main", "default · 1 commit"),
            ("agent/old", "2 commits"),
            ("agent/task", "HEAD")
        ]
    );
    assert!(options[0].current && options[0].stale);
    assert!(options[1..].iter().all(|o| !o.current && !o.stale));
    Ok(())
}

#[test]
fn search_offers_a_literal_ref_unless_the_exact_ref_is_listed() -> Result<(), Box<dyn Error>> {
    let doc = DocumentBuilder::stale_review().pinned_to("agent/old").build();
    let stack = doc.commits.as_ref().ok_or("stack")?;
    let options = base_options(stack, " AGENT ");
    assert_eq!(
        options.iter().map(|o| (o.name(), o.current)).collect::<Vec<_>>(),
        [("agent/old", true), ("agent/task", false), ("AGENT", false)]
    );
    for (query, expected) in [("agent/old", vec!["agent/old"]), (" AGENT/OLD ", vec!["agent/old", "AGENT/OLD"])] {
        assert_eq!(base_options(stack, query).iter().map(BaseOption::name).collect::<Vec<_>>(), expected);
    }
    assert_eq!(base_options(stack, "auto")[0].detail, "origin/main");
    let typed = base_options(stack, " v1.2 ");
    let [option] = typed.as_slice() else { return Err("expected literal ref".into()) };
    assert_eq!(option.selection, BaseSelection::Ref("v1.2".into()));
    assert_eq!(option.detail, "Use as base");
    Ok(())
}
