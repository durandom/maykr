//! What `maykrd check` says of the bell: whether its file is read, and
//! whether the program it names is one. The program is not run: that would
//! ring the Slayer, and `maykrd ring` does it.

use maykr_daemon::Home;
use maykr_daemon::bell::{self, BELL};

use crate::check::{Report, Status, is_program};

pub(crate) fn check(home: &Home, report: &mut Report) {
    let program = match bell::load(home) {
        Ok(Some(file)) => file.channel.program,
        Ok(None) => {
            report.fix(
                Status::Note,
                BELL,
                "it is not there: nobody is rung, and a decision waits in the Inbox until the \
                 Slayer looks",
                "write it if a phone is to ring: [channel] program = the absolute path of a \
                 program that takes a text at its standard input and ends with 0 when it was sent",
            );
            return;
        }
        Err(error) => {
            report.fix(Status::Wrong, BELL, error, "correct the file");
            return;
        }
    };
    let shown = program.display();
    match is_program(&program) {
        Ok(()) => report.add(
            Status::Ok,
            BELL,
            format!("it rings with {shown}; `maykrd ring` tries that"),
        ),
        Err(why) => report.fix(
            Status::Missing,
            BELL,
            format!("the program that rings: {shown} {why}"),
            "install the program there, or name where it is",
        ),
    }
}
