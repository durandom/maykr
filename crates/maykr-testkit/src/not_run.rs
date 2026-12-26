//! What a test says that did nothing.

use std::fmt::Display;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// The file that the check collects these lines in, and shows at its end.
pub const NOT_RUN_ENV: &str = "MAYKR_TEST_NOT_RUN";

/// Says that this test was not run, and why, on a line of its own:
/// `not run: <test>: <why>`. For a test whose real tool was left out by its
/// switch, or that runs only when somebody asks for it.
///
/// The test harness keeps back what a test that passed has printed, and the
/// test would look like one that was run. So the line goes into the file that
/// `scripts/check.sh` names, too.
pub fn not_run(why: &dyn Display) {
    let thread = std::thread::current();
    let test = thread.name().unwrap_or("a test");
    let line = format!("not run: {test}: {why}\n");
    eprint!("{line}");
    if let Some(file) = std::env::var_os(NOT_RUN_ENV) {
        add(Path::new(&file), &line).expect("the file of the tests that were not run");
    }
}

/// One write to the end: lines of tests that run at the same time do not mix.
fn add(file: &Path, line: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new().append(true).create(true).open(file)?;
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_of_tests_that_run_at_the_same_time_are_all_there_and_whole() {
        let file = std::env::temp_dir().join(format!("maykr-not-run-{}", std::process::id()));
        std::thread::scope(|scope| {
            for n in 0..8 {
                let file = &file;
                scope.spawn(move || add(file, &format!("not run: test_{n}: no tool\n")).unwrap());
            }
        });
        let said = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let mut lines: Vec<&str> = said.lines().collect();
        lines.sort_unstable();
        assert_eq!(lines.len(), 8, "{said}");
        for (n, line) in lines.iter().enumerate() {
            assert_eq!(*line, format!("not run: test_{n}: no tool"));
        }
    }
}
