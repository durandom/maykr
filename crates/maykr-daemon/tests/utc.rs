//! A time as text: what is printed reads back, and nothing else does.

use maykr_daemon::{parse_utc, utc};

#[test]
fn a_time_reads_back_as_it_was_printed() {
    assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_utc("2026-12-23T04:26:40Z"), Some(1_798_000_000_000));
    // Every day of more than two hundred years, at 12:34:56. The year 2000
    // had a leap day, the year 2100 has none.
    for day in 0..85_000 {
        let millis = day * 86_400_000 + 45_296_000;
        let text = utc(millis);
        assert_eq!(parse_utc(&text), Some(millis), "{text}");
    }
}

#[test]
fn a_text_that_is_no_time_is_not_guessed() {
    let wrong = [
        // Nothing, a word, a part of a time, another zone, another way to
        // write it.
        "",
        "yesterday",
        "2026-12-23",
        "2026-12-23T04:26Z",
        "2026-12-23T04:26:40",
        "2026-12-23T05:26:40+01:00",
        "2026-12-23 04:26:40Z",
        "2026-12-23T04:26:40.5Z",
        "2026-12-23T04:26:40Z ",
        "2026-12-23T04:26:+4Z",
        // A month, a day, an hour, a minute and a second there is not.
        "2026-00-23T04:26:40Z",
        "2026-13-23T04:26:40Z",
        "2026-12-00T04:26:40Z",
        "2026-02-30T04:26:40Z",
        "2100-02-29T04:26:40Z",
        "2026-04-31T04:26:40Z",
        "2026-12-23T24:00:00Z",
        "2026-12-23T99:26:40Z",
        "2026-12-23T04:60:40Z",
        "2026-12-23T04:26:60Z",
        // Before the clock began.
        "1969-12-31T23:59:59Z",
        "0000-01-01T00:00:00Z",
        // Characters of more than one byte, at the places that are cut.
        "202é-12-23T04:26:40Z",
        "2026-12-23T04:26:4éZ",
    ];
    for text in wrong {
        assert_eq!(parse_utc(text), None, "{text:?}");
    }
}
