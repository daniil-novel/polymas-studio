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

#[test]
fn temporary_team_returns_members_to_permanent_channels() {
    use polymas_core::team_study::{CaseStudy, Collaboration, Mode, Study};
    let mut study = Study::new(
        CaseStudy::default(),
        Mode::Intervention,
        &Default::default(),
    )
    .unwrap();
    study.settings.collaboration = Collaboration::Flash;
    assert_eq!(study.member("qa1").unwrap().channel, "operations");
    study.start_flash();
    assert_eq!(study.member("qa1").unwrap().channel, "flash");
    assert_eq!(study.member("d4").unwrap().channel, "flash");
    assert_eq!(study.member("a3").unwrap().channel, "flash");
    study.start_flash();
    assert_eq!(study.context_version, 2);
    study.close_flash();
    assert_eq!(study.member("qa1").unwrap().channel, "operations");
    assert_eq!(study.member("d4").unwrap().channel, "platform");
    assert_eq!(study.member("a3").unwrap().channel, "integrations");
}

#[test]
fn study_roster_groups_distinct_fictional_portraits_by_stable_seat() {
    use polymas_core::team_study::{CaseStudy, Mode, Study};
    use std::collections::BTreeSet;

    let study = Study::new(
        CaseStudy::default(),
        Mode::Intervention,
        &Default::default(),
    )
    .unwrap();
    let mut names = BTreeSet::new();
    let mut ages = BTreeSet::new();
    for seat in &study.members {
        for field in [
            "displayName",
            "age",
            "education",
            "emotions",
            "risk",
            "recovery",
        ] {
            assert!(
                seat.portrait.fields.contains_key(field),
                "{}: {field}",
                seat.id
            );
        }
        names.insert(&seat.portrait.fields["displayName"]);
        ages.insert(&seat.portrait.fields["age"]);
    }
    assert_eq!(names.len(), 19);
    assert!(ages.len() >= 10);
}

#[test]
fn temporary_team_selects_another_qa_when_the_default_lacks_the_required_skill() {
    use polymas_core::team_study::{CaseStudy, Collaboration, Mode, Study};

    let mut study = Study::new(
        CaseStudy::default(),
        Mode::Intervention,
        &Default::default(),
    )
    .unwrap();
    study.settings.collaboration = Collaboration::Flash;
    study
        .members
        .iter_mut()
        .find(|seat| seat.id == "qa1")
        .unwrap()
        .skills
        .clear();
    study.start_flash();
    assert_eq!(study.member("qa2").unwrap().channel, "flash");
    assert_eq!(study.member("qa1").unwrap().channel, "operations");
}
