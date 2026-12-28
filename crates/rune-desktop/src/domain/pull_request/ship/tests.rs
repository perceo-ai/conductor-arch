use super::*;

fn strip(kind: GitStateKind) -> Strip {
    Strip {
        standing: Standing::Git(kind),
        pull_request: Some(7),
        counts: None,
    }
}

fn said(step: NextStep) -> Said {
    Said {
        step: Some(step),
        run: None,
        ships: true,
    }
}

pub(crate) fn run(state: ShipState, step: Option<NextStep>, note: &str) -> ShipRun {
    ShipRun {
        id: 1,
        workspace: "payments-audit".to_owned(),
        repository_id: 1,
        thread_id: 12,
        started_by: StartedBy::PersonInApp,
        state,
        step,
        note: note.to_owned(),
        head: None,
        head_since: None,
        tried: archductor_core::ship::run::Tried::default(),
        base: None,
        without_bot: None,
        started_at: 0,
        updated_at: 0,
    }
}

fn merge() -> NextStep {
    NextStep::Merge {
        head: "abc".to_owned(),
        base: "main".to_owned(),
    }
}

fn late() -> NextStep {
    NextStep::NeedsPerson {
        reason: NeedsPerson::ReviewBotLate,
    }
}

#[test]
fn without_an_answer_the_strip_offers_what_it_always_did() {
    let offer = Offer::of(&strip(GitStateKind::Ready), &Said::default());
    assert_eq!(offer.next, Some(NextButton::Ask(Action::Merge)));
    assert_eq!((offer.notice, offer.ship), (None, false));
}

#[test]
fn what_only_github_knows_wins_over_green_checks() {
    let ready = strip(GitStateKind::Ready);
    let next = |step: NextStep| {
        let offer = Offer::of(&ready, &said(step));
        (offer.notice, offer.next)
    };
    assert_eq!(
        next(NextStep::AnswerReview { threads: 2 }),
        (
            Some(Notice::ReviewComments),
            Some(NextButton::Ask(Action::AnswerReview))
        )
    );
    assert_eq!(
        next(NextStep::ResolveConflicts),
        (
            Some(Notice::BaseConflicts),
            Some(NextButton::Ask(Action::ResolveConflicts))
        )
    );
    assert_eq!(
        next(NextStep::MarkReady),
        (
            Some(Notice::Draft),
            Some(NextButton::Take(NextStep::MarkReady))
        )
    );
    assert_eq!(
        next(NextStep::WaitForReview),
        (Some(Notice::WaitingForReview), None)
    );
    assert_eq!(
        next(NextStep::NeedsPerson {
            reason: NeedsPerson::UnknownCheck
        }),
        (Some(Notice::UnknownCheck), None)
    );
}

#[test]
fn the_merge_is_the_services_and_needs_no_second_button() {
    let offer = Offer::of(&strip(GitStateKind::Ready), &said(merge()));
    assert_eq!(offer.next, Some(NextButton::Take(merge())));
    assert!(!offer.ship);
    // A check that failed since then is what counts.
    let failed = Offer::of(&strip(GitStateKind::ChecksFailed), &said(merge()));
    assert_eq!(failed.next, Some(NextButton::Ask(Action::FixChecks)));
}

#[test]
fn unpushed_work_comes_before_what_github_says() {
    let offer = Offer::of(&strip(GitStateKind::Unpushed), &said(merge()));
    assert_eq!(offer.next, Some(NextButton::Ask(Action::Push)));
    assert!(offer.ship);
}

#[test]
fn while_checks_run_only_shipping_is_offered() {
    let waiting = said(NextStep::WaitForChecks { checks: Vec::new() });
    let offer = Offer::of(&strip(GitStateKind::ChecksRunning), &waiting);
    assert_eq!((offer.next, offer.ship), (None, true));
}

#[test]
fn a_late_review_bot_can_be_left_out_with_or_without_a_run() {
    let ready = strip(GitStateKind::Ready);
    for run in [
        None,
        Some(run(ShipState::NeedsPerson, Some(late()), "late")),
    ] {
        let offer = Offer::of(
            &ready,
            &Said {
                run,
                ..said(late())
            },
        );
        assert_eq!(offer.notice, Some(Notice::ReviewBotLate));
        assert_eq!(offer.next, Some(NextButton::GoWithoutBot));
        assert!(!offer.ship);
    }
}

#[test]
fn a_run_at_work_shows_where_it_is_and_can_be_stopped() {
    let said = Said {
        run: Some(run(ShipState::Working, None, "Wait for the checks: build")),
        ..said(merge())
    };
    for kind in [GitStateKind::Ready, GitStateKind::Uncommitted] {
        let offer = Offer::of(&strip(kind), &said);
        assert_eq!(
            offer.notice,
            Some(Notice::Shipping("Wait for the checks: build".to_owned()))
        );
        assert_eq!(offer.next, Some(NextButton::StopShipping));
        assert_eq!(offer.started_by, Some(StartedBy::PersonInApp));
    }
    let merged = Offer::of(&strip(GitStateKind::Merged), &said);
    assert_eq!(merged, Offer::default(), "merged by hand meanwhile");
}

#[test]
fn a_merge_says_who_started_it() {
    let said = Said {
        run: Some(run(ShipState::Merged, Some(NextStep::Merged), "merged")),
        ..Said::default()
    };
    let merged = Offer::of(&strip(GitStateKind::Merged), &said);
    assert_eq!(merged.started_by, Some(StartedBy::PersonInApp));
    // A pull request opened after it was not shipped by that run.
    let next = Offer::of(&strip(GitStateKind::Ready), &said);
    assert_eq!(next.started_by, None);
}

#[test]
fn why_a_run_ended_shows_until_something_else_is_to_do() {
    let ended = Some(run(
        ShipState::NeedsPerson,
        Some(merge()),
        "It did not work twice",
    ));
    let same = Said {
        run: ended.clone(),
        ..said(merge())
    };
    let ready = strip(GitStateKind::Ready);
    assert_eq!(
        Offer::of(&ready, &same).notice,
        Some(Notice::NeedsYou("It did not work twice".to_owned()))
    );
    let moved_on = Said {
        run: ended,
        ..said(NextStep::MarkReady)
    };
    assert_eq!(Offer::of(&ready, &moved_on).notice, Some(Notice::Draft));
}
