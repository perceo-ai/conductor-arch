use super::times::Zone;
use super::*;

/// Central Europe in 2027: clocks go forward on 28 March at 01:00 UTC and
/// back on 31 October at 01:00 UTC.
pub(super) struct Berlin;

const FORWARD: i64 = 1_806_195_600;
const BACK: i64 = 1_824_944_400;

impl Zone for Berlin {
    fn offset(&self, at: i64) -> Option<i64> {
        Some(if (FORWARD..BACK).contains(&at) {
            7_200
        } else {
            3_600
        })
    }
}

/// Monday, 4 January 2027, 00:00 in Berlin.
pub(super) const MONDAY: i64 = 1_799_017_200;
pub(super) const HOUR: i64 = 3_600;
pub(super) const DAY: i64 = 24 * HOUR;

fn times(when: &When, from: i64, count: usize) -> Vec<i64> {
    let mut last = from;
    (0..count)
        .map(|_| {
            last = when.next_after(last, &Berlin).unwrap();
            last
        })
        .collect()
}

#[test]
fn a_day_begins_and_ends_with_the_clock_here() {
    let nine = When::Day { hour: 9, minute: 0 };
    assert_eq!(
        times(&nine, MONDAY, 2),
        [MONDAY + 9 * HOUR, MONDAY + DAY + 9 * HOUR]
    );
    // At the very time, the next one is tomorrow's.
    assert_eq!(
        times(&nine, MONDAY + 9 * HOUR, 1),
        [MONDAY + DAY + 9 * HOUR]
    );
}

#[test]
fn weekdays_leave_out_the_weekend_and_weeks_keep_to_their_days() {
    let friday = MONDAY + 4 * DAY + 9 * HOUR;
    let weekdays = When::Weekday { hour: 9, minute: 0 };
    assert_eq!(times(&weekdays, friday, 1), [MONDAY + 7 * DAY + 9 * HOUR]);

    let week = When::Week {
        days: vec![Weekday::Monday, Weekday::Sunday],
        hour: 0,
        minute: 30,
    };
    assert_eq!(
        times(&week, MONDAY, 3),
        [
            MONDAY + 1_800,
            MONDAY + 6 * DAY + 1_800,
            MONDAY + 7 * DAY + 1_800
        ]
    );
    // Once a week, asked right after it.
    let once = When::Week {
        days: vec![Weekday::Monday],
        hour: 0,
        minute: 0,
    };
    assert_eq!(times(&once, MONDAY, 1), [MONDAY + 7 * DAY]);
}

#[test]
fn a_time_the_clock_jumps_over_comes_right_after_the_jump() {
    let half_past_two = When::Day {
        hour: 2,
        minute: 30,
    };
    // 28 March has no 02:30; the clock goes from 01:59 to 03:00.
    let before = FORWARD - 12 * HOUR;
    assert_eq!(
        times(&half_past_two, before, 2),
        [FORWARD, FORWARD + 23 * HOUR + 1_800]
    );
}

#[test]
fn a_time_that_comes_twice_is_used_once() {
    let half_past_two = When::Day {
        hour: 2,
        minute: 30,
    };
    // On 31 October 02:30 comes at 00:30 and again at 01:30 UTC.
    assert_eq!(
        times(&half_past_two, BACK - 12 * HOUR, 2),
        [BACK - 1_800, BACK - 1_800 + 25 * HOUR]
    );
}

#[test]
fn every_real_hour_counts_when_the_clock_changes() {
    let quarter_past = When::Hour { minute: 15 };
    for change in [FORWARD, BACK] {
        let from = change - 2 * HOUR;
        assert_eq!(
            times(&quarter_past, from, 4),
            [900, HOUR + 900, 2 * HOUR + 900, 3 * HOUR + 900].map(|after| from + after)
        );
    }
}

#[test]
fn the_clock_here_can_be_read() {
    let here = times::Here::new().unwrap();
    let nine = When::Day { hour: 9, minute: 0 };
    let next = nine.next_after(MONDAY, &here).unwrap();
    assert!((MONDAY..=MONDAY + 2 * DAY).contains(&next));
}

#[test]
fn a_schedule_that_makes_no_sense_is_refused() {
    let spec = |name: &str, prompt: &str, when: When, provider: &str| ScheduleSpec {
        name: name.to_owned(),
        prompt: prompt.to_owned(),
        when,
        target: Target::NewWorkspace {
            repository: "demo".to_owned(),
            provider: provider.to_owned(),
            model: Some("  ".to_owned()),
            draft_pr: false,
        },
    };
    let nine = || When::Day { hour: 9, minute: 0 };
    let good = spec(" Look  for\nbugs ", " Look ", nine(), "claude")
        .checked()
        .unwrap();
    assert_eq!(
        (good.name.as_str(), good.prompt.as_str()),
        ("Look for bugs", "Look")
    );
    assert!(matches!(
        good.target,
        Target::NewWorkspace { model: None, .. }
    ));

    let no_days = When::Week {
        days: vec![],
        hour: 9,
        minute: 0,
    };
    for wrong in [
        spec(" ", "Look", nine(), "claude"),
        spec("Look", "\n", nine(), "claude"),
        spec(&"x".repeat(61), "Look", nine(), "claude"),
        spec("Look", "Look", nine(), "shell"),
        spec("Look", "Look", no_days, "claude"),
        spec("Look", "Look", When::Hour { minute: 60 }, "claude"),
        spec(
            "Look",
            "Look",
            When::Day {
                hour: 24,
                minute: 0,
            },
            "claude",
        ),
    ] {
        assert!(wrong.clone().checked().is_err(), "{wrong:?}");
    }
}

#[test]
fn days_are_read_from_their_names() {
    assert_eq!(Weekday::parse("Mon"), Some(Weekday::Monday));
    assert_eq!(Weekday::parse(" sunday "), Some(Weekday::Sunday));
    assert_eq!(Weekday::parse("mo"), None);
}
