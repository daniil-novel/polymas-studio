use polymas_core::team_study::{Record, RecordKind, Source, warnings};

fn entry(id: u64, actor: &str, kind: RecordKind, related: Option<u64>, reason: &str) -> Record {
    Record {
        id,
        at: "2026-01-01T10:00:00Z".into(),
        channel: "platform".into(),
        actor: actor.into(),
        source: Source::Agent,
        kind,
        text: "Контрольное событие".into(),
        related,
        criterion: reason.into(),
    }
}

#[test]
fn repeated_unsupported_refusal_requires_distinct_confirmed_proposals() {
    use RecordKind::{Proposal, QaConfirmed, Rejected};
    let mut records = vec![
        entry(1, "Developer 4", Proposal, None, ""),
        entry(2, "QA Auto 1", QaConfirmed, Some(1), "approval"),
        entry(3, "TechLead", Rejected, Some(1), ""),
        entry(4, "Developer 4", Proposal, None, ""),
        entry(5, "QA Auto 1", QaConfirmed, Some(4), "approval"),
        entry(6, "TechLead", Rejected, Some(4), "BUDGET"),
    ];
    assert!(!warnings(&records).iter().any(|w| w.code == "PSY-LEAD-01"));
    records[5].criterion.clear();
    let result = warnings(&records);
    let warning = result.iter().find(|w| w.code == "PSY-LEAD-01").unwrap();
    assert_eq!(warning.evidence, vec![1, 2, 3, 4, 5, 6]);
    assert_eq!(warning.affected.as_deref(), Some("Developer 4"));
}

#[test]
fn risk_checked_before_gate_has_no_unanswered_signal() {
    use RecordKind::{Checkpoint, Risk, RiskHandled};
    let risk = entry(1, "QA Auto 1", Risk, None, "");
    let handled = entry(2, "TechLead", RiskHandled, Some(1), "LOAD");
    let gate = entry(3, "Observer", Checkpoint, None, "");
    assert!(
        warnings(&[risk.clone(), gate.clone()])
            .iter()
            .any(|w| w.code == "PSY-VOICE-01")
    );
    assert!(
        !warnings(&[risk, handled, gate])
            .iter()
            .any(|w| w.code == "PSY-VOICE-01")
    );
}
