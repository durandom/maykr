//! The terminal a client runs in, as rex tells the programs it starts:
//! the name of the terminal in their environment, and the processes a
//! program runs under.
//!
//! Only the binary `maykr` asks here. It hands what it gets to the
//! environment of the client as plain values, so the libraries of the CLI
//! know no mux and read no process table, and neither do their tests.
//!
//! Nothing here proves anything. A program started elsewhere can inherit
//! the name, and anybody can set it. The daemon asks the server of the mux
//! whether the terminal is there and which program is in front of it, and
//! takes the name only when that program is one of the processes named
//! here.

use std::process::Command;

/// The environment variable rex sets for every program of a terminal: the
/// name of that terminal, as the server knows it.
pub const NAME_ENV: &str = "REX_BLOCK";

/// The name of the terminal this process runs in, as its environment says.
/// `None`: it says none.
pub fn name() -> Option<String> {
    name_from(|name| std::env::var(name).ok())
}

fn name_from(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    var(NAME_ENV).filter(|name| !name.is_empty())
}

/// The processes this one runs under, nearest first: its parent, the
/// parent of that, and so on. This process itself is left out. Typed at
/// the prompt of a shell it is the program in front of its terminal for a
/// moment, and a terminal is taken for a program that stays.
///
/// Empty where the processes of the host cannot be listed: then no
/// terminal is found for the caller.
pub fn above() -> Vec<u32> {
    let own = std::process::id();
    let lineage = ancestors(&process_table(), own);
    lineage.into_iter().filter(|pid| *pid != own).collect()
}

/// `pid -> ppid` for all processes, from `ps`. Empty when it cannot be
/// asked.
fn process_table() -> Vec<(u32, u32)> {
    let Ok(out) = Command::new("ps").args(["-axo", "pid=,ppid="]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut numbers = line.split_whitespace().map(str::parse::<u32>);
            Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
        })
        .collect()
}

/// `pid` and all its ancestors, nearest first.
fn ancestors(table: &[(u32, u32)], pid: u32) -> Vec<u32> {
    let mut lineage = vec![pid];
    let mut current = pid;
    while let Some(&(_, parent)) = table.iter().find(|(known, _)| *known == current) {
        if parent <= 1 || lineage.contains(&parent) {
            break;
        }
        lineage.push(parent);
        current = parent;
    }
    lineage
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestors_walk_up_to_init_and_stop_on_cycles() {
        let table = [(50, 40), (40, 30), (30, 1), (7, 8), (8, 7)];
        assert_eq!(ancestors(&table, 50), vec![50, 40, 30]);
        assert_eq!(ancestors(&table, 7), vec![7, 8]);
        assert_eq!(ancestors(&table, 99), vec![99]);
    }

    #[test]
    fn the_processes_above_start_at_the_parent_and_leave_this_one_out() {
        let above = above();
        assert_eq!(above.first(), Some(&std::os::unix::process::parent_id()));
        assert!(!above.contains(&std::process::id()), "{above:?}");
    }

    #[test]
    fn the_name_is_what_the_environment_says_and_none_where_it_says_nothing() {
        let says =
            |value: &'static str| move |name: &str| (name == NAME_ENV).then(|| value.to_owned());
        assert_eq!(name_from(says("block:0a1b")), Some("block:0a1b".to_owned()));
        assert_eq!(name_from(says("")), None);
        assert_eq!(name_from(|_| None), None);
    }
}
