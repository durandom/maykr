//! The contract of the Checkouts facade (`maykr_core::checkout::Checkouts`):
//! what a look at a path must find, whoever looks.
//!
//! ```text
//! maykr_testkit::checkouts_contract!(|| Box::new(MyBench::new()));
//! ```
//!
//! A bench makes repositories below the home of an Arena's user, as the
//! cases describe them (`Made`), and says what its ground holds, so that a
//! case can see that a look changed nothing.

use std::path::PathBuf;

use maykr_core::ArenaName;
use maykr_core::checkout::{BaseFrom, Checkout, Checkouts, Layout, LookError};

pub use crate::fake_checkouts::{Made, MadeOld};

/// An Arena to look at paths on.
pub trait CheckoutsBench {
    fn checkouts(&self) -> &dyn Checkouts;

    fn arena(&self) -> ArenaName;

    /// An Arena that cannot be asked.
    fn away(&self) -> ArenaName;

    /// The home of the Arena's user.
    fn home(&self) -> PathBuf;

    /// The address of a remote that says this is its main line when it is
    /// asked, or of one that does not answer. Nothing of it leaves the
    /// machine.
    fn remote(&mut self, says: Option<&str>) -> String;

    /// Makes a repository below the home.
    fn make(&mut self, made: &Made);

    /// Makes a directory below the home.
    fn dir(&mut self, below: &str);

    /// Makes a file below the home.
    fn file(&mut self, below: &str);

    /// Everything the Arena holds below the home, as a text.
    fn ground(&self) -> String;
}

/// Lists the cases once; see `bead_contract`.
macro_rules! cases {
    ($($name:ident),+ $(,)?) => {
        /// Every case of the contract, by name.
        pub const CASES: &[(&str, fn(&mut dyn CheckoutsBench))] = &[
            $((stringify!($name), $name)),+
        ];

        /// Expands to one test per case of the Checkouts contract. The
        /// argument is an expression that can be called without arguments
        /// and gives a bench in a box. A mark in front of the expression
        /// goes on every case: `#[ignore = "..."]` keeps a contract that
        /// needs a real tool out of the everyday check.
        #[macro_export]
        macro_rules! checkouts_contract {
            (#[$mark:meta] $make:expr) => {
                $(
                    #[test]
                    #[$mark]
                    fn $name() {
                        $crate::checkouts_contract::run_case(stringify!($name), &mut *($make)());
                    }
                )+
            };
            ($make:expr) => {
                $crate::checkouts_contract!(#[cfg(test)] $make);
            };
        }
    };
}

cases![
    a_plain_clone_says_where_it_lies_its_remotes_its_main_line_and_its_signs,
    a_linked_worktree_is_resolved_to_its_main_checkout,
    a_bare_directory_with_its_worktrees_beside_it_is_taken_whole,
    a_bare_repository_alone_has_no_directory_to_work_in,
    a_bare_directory_without_any_worktree_has_no_files_to_work_in,
    a_worktree_of_a_bare_repository_is_taken_itself,
    the_main_line_is_what_the_checkout_knows_else_what_its_remote_says,
    an_old_store_says_what_its_files_say_and_no_more,
    a_tilde_is_the_home_of_the_arenas_user,
    what_is_no_checkout_says_what_it_is,
    a_repository_without_a_remote_is_found_and_has_none,
    a_look_changes_nothing,
    an_arena_that_cannot_be_asked_is_unreachable,
];

/// Runs one case by name.
pub fn run_case(name: &str, bench: &mut dyn CheckoutsBench) {
    let case = CASES.iter().find(|(known, _)| *known == name);
    let (_, case) = case.unwrap_or_else(|| panic!("no case is called {name}"));
    case(bench);
}

const FORGE: &str = "git@forge.example:acme/widget.git";
const FORK: &str = "https://forge.example/me/widget.git";

fn at(bench: &dyn CheckoutsBench, below: &str) -> String {
    bench.home().join(below).display().to_string()
}

fn look(bench: &dyn CheckoutsBench, below: &str) -> Checkout {
    let path = at(bench, below);
    let looked = bench.checkouts().look(&bench.arena(), &path);
    looked.unwrap_or_else(|error| panic!("{path}: {error}"))
}

fn refused(bench: &dyn CheckoutsBench, path: &str) -> String {
    match bench.checkouts().look(&bench.arena(), path) {
        Err(LookError::Nothing { reason }) => reason,
        other => panic!("{path} must hold nothing to onboard, got {other:?}"),
    }
}

fn names(checkout: &Checkout) -> Vec<(&str, &str)> {
    let remotes = checkout.remotes.iter();
    remotes
        .map(|remote| (remote.name.as_str(), remote.url.as_str()))
        .collect()
}

fn pairs(remotes: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(name, url): &(&str, &str)| ((*name).to_owned(), (*url).to_owned());
    remotes.iter().map(owned).collect()
}

fn words(all: &[&str]) -> Vec<String> {
    all.iter().map(|word| (*word).to_owned()).collect()
}

/// A plain clone with a remote `origin` whose main line it knows.
fn widget(dir: &str) -> Made {
    Made {
        dir: dir.to_owned(),
        remotes: pairs(&[("origin", FORGE)]),
        head: Some("main".to_owned()),
        ..Made::default()
    }
}

fn a_plain_clone_says_where_it_lies_its_remotes_its_main_line_and_its_signs(
    bench: &mut dyn CheckoutsBench,
) {
    bench.make(&Made {
        // In the order a repository lists them: by their names.
        remotes: pairs(&[("fork", FORK), ("origin", FORGE)]),
        head: Some("trunk".to_owned()),
        // Not in the order they are looked for.
        signs: words(&["Cargo.toml", "scripts/check.sh"]),
        ..widget("work/Widget")
    });
    bench.dir("work/Widget/src/deep");

    let found = look(bench, "work/Widget");

    assert_eq!(found.layout, Layout::Plain);
    assert_eq!(found.top, Some(bench.home().join("work/Widget")));
    assert_eq!(found.name.as_deref(), Some("Widget"));
    assert_eq!(names(&found), [("fork", FORK), ("origin", FORGE)]);
    assert_eq!(found.remote().map(|r| r.name.as_str()), Some("origin"));
    assert_eq!(found.base.as_deref(), Some("trunk"));
    assert_eq!(found.base_from, BaseFrom::Checkout);
    assert_eq!(found.signs, ["scripts/check.sh", "Cargo.toml"]);
    assert_eq!(found.old, None);
    assert_eq!(
        found.key().map(|key| key.to_string()).ok().as_deref(),
        Some("widget")
    );
    // Asked from anywhere inside it, the answer is the same.
    assert_eq!(look(bench, "work/Widget/src/deep"), found);
}

fn a_linked_worktree_is_resolved_to_its_main_checkout(bench: &mut dyn CheckoutsBench) {
    bench.make(&Made {
        worktrees: words(&["work/widget-feature"]),
        signs: words(&["Makefile"]),
        old: Some(MadeOld {
            prefix: Some("wd".to_owned()),
            ..MadeOld::default()
        }),
        ..widget("work/widget")
    });

    let found = look(bench, "work/widget-feature");

    let main = bench.home().join("work/widget");
    assert_eq!(found.layout, Layout::Worktree);
    assert_eq!(found.top, Some(main.clone()));
    assert_eq!(found.name.as_deref(), Some("widget"));
    assert_eq!(names(&found), [("origin", FORGE)]);
    // The signs and the old store are those of the main checkout.
    assert_eq!(found.signs, ["Makefile"]);
    let old = found
        .old
        .as_ref()
        .expect("the old store of the main checkout");
    assert_eq!((&old.dir, old.prefix.as_deref()), (&main, Some("wd")));
    // The main checkout itself is a plain clone, and else the same.
    let plain = look(bench, "work/widget");
    assert_eq!(plain.layout, Layout::Plain);
    assert_eq!(
        Checkout {
            layout: Layout::Worktree,
            ..plain
        },
        found
    );
}

fn a_bare_directory_with_its_worktrees_beside_it_is_taken_whole(bench: &mut dyn CheckoutsBench) {
    bench.make(&Made {
        layout: Layout::BareWithWorktrees,
        worktrees: words(&["work/gadget/main", "work/gadget/feature"]),
        signs: words(&["Cargo.toml"]),
        old: Some(MadeOld {
            in_bare: true,
            prefix: Some("gd".to_owned()),
            beads: Some(3),
        }),
        ..widget("work/gadget")
    });

    let found = look(bench, "work/gadget");

    let around = bench.home().join("work/gadget");
    assert_eq!(found.layout, Layout::BareWithWorktrees);
    assert_eq!(found.top, Some(around.clone()));
    assert_eq!(found.name.as_deref(), Some("gadget"));
    assert_eq!(names(&found), [("origin", FORGE)]);
    assert_eq!(found.base.as_deref(), Some("main"));
    // The signs are those of the worktree of the main line.
    assert_eq!(found.signs, ["Cargo.toml"]);
    let old = found
        .old
        .as_ref()
        .expect("the old store in the bare directory");
    assert_eq!(old.dir, around.join(".bare"));
    assert_eq!((old.prefix.as_deref(), old.beads), (Some("gd"), Some(3)));
    // The key is the prefix of the old store.
    assert_eq!(
        found.key().map(|key| key.to_string()).ok().as_deref(),
        Some("gd")
    );
    // One of its worktrees names the same.
    assert_eq!(look(bench, "work/gadget/feature"), found);
}

fn a_bare_repository_alone_has_no_directory_to_work_in(bench: &mut dyn CheckoutsBench) {
    bench.make(&Made {
        layout: Layout::Bare,
        ..widget("srv/widget.git")
    });

    let found = look(bench, "srv/widget.git");

    assert_eq!(found.layout, Layout::Bare);
    assert_eq!(found.top, None);
    assert_eq!(found.name.as_deref(), Some("widget.git"));
    assert_eq!(names(&found), [("origin", FORGE)]);
    assert_eq!(found.signs, Vec::<String>::new());
}

fn a_bare_directory_without_any_worktree_has_no_files_to_work_in(bench: &mut dyn CheckoutsBench) {
    bench.make(&Made {
        layout: Layout::BareWithWorktrees,
        ..widget("work/gadget")
    });

    for path in ["work/gadget", "work/gadget/.bare"] {
        let found = look(bench, path);
        assert_eq!((found.layout, found.top.as_ref()), (Layout::Bare, None));
        assert_eq!(found.name.as_deref(), Some("gadget"));
    }
}

fn a_worktree_of_a_bare_repository_is_taken_itself(bench: &mut dyn CheckoutsBench) {
    bench.make(&Made {
        layout: Layout::Bare,
        worktrees: words(&["work/feature"]),
        ..widget("srv/widget.git")
    });

    let found = look(bench, "work/feature");

    assert_eq!(found.layout, Layout::LoneWorktree);
    assert_eq!(found.top, Some(bench.home().join("work/feature")));
}

fn the_main_line_is_what_the_checkout_knows_else_what_its_remote_says(
    bench: &mut dyn CheckoutsBench,
) {
    let made = |bench: &mut dyn CheckoutsBench, dir: &str, head: Option<&str>, says| {
        let address = bench.remote(says);
        bench.make(&Made {
            dir: dir.to_owned(),
            remotes: pairs(&[("origin", &address)]),
            head: head.map(str::to_owned),
            remote_says: says.map(str::to_owned),
            ..Made::default()
        });
    };
    made(bench, "work/knows", Some("trunk"), Some("other"));
    made(bench, "work/asks", None, Some("stable"));
    made(bench, "work/alone", None, None);

    let base = |bench: &dyn CheckoutsBench, dir: &str| {
        let found = look(bench, dir);
        (found.base, found.base_from)
    };
    // What the checkout knows is not asked for again.
    let knows = (Some("trunk".to_owned()), BaseFrom::Checkout);
    assert_eq!(base(bench, "work/knows"), knows);
    let asked = (Some("stable".to_owned()), BaseFrom::Remote);
    assert_eq!(base(bench, "work/asks"), asked);
    // A remote that does not answer leaves it open: it is no error.
    assert_eq!(base(bench, "work/alone"), (None, BaseFrom::Nobody));
}

fn an_old_store_says_what_its_files_say_and_no_more(bench: &mut dyn CheckoutsBench) {
    let made = |bench: &mut dyn CheckoutsBench, dir: &str, old: Option<MadeOld>| {
        bench.make(&Made { old, ..widget(dir) });
    };
    let says_all = MadeOld {
        in_bare: false,
        prefix: Some("wd".to_owned()),
        beads: Some(12),
    };
    made(bench, "work/all", Some(says_all));
    made(bench, "work/silent", Some(MadeOld::default()));
    made(bench, "work/none", None);

    let old = |bench: &dyn CheckoutsBench, dir: &str| look(bench, dir).old;
    let all = old(bench, "work/all").expect("an old store");
    assert_eq!(all.dir, bench.home().join("work/all"));
    assert_eq!((all.prefix.as_deref(), all.beads), (Some("wd"), Some(12)));
    // One whose files say nothing is there, and that is all that is said.
    let silent = old(bench, "work/silent").expect("an old store");
    assert_eq!((silent.prefix, silent.beads), (None, None));
    assert_eq!(old(bench, "work/none"), None);
}

fn a_tilde_is_the_home_of_the_arenas_user(bench: &mut dyn CheckoutsBench) {
    bench.make(&widget("work/widget"));
    let arena = bench.arena();

    let by_home = bench.checkouts().look(&arena, "~/work/widget");

    assert_eq!(by_home.ok(), Some(look(bench, "work/widget")));
    // The home itself holds no repository, and is found.
    let home = refused(bench, "~");
    assert!(home.contains("is no git checkout"), "{home}");
    // Only at the beginning, and only alone or before a slash.
    let other = refused(bench, "~other/work/widget");
    assert!(other.contains("no absolute path"), "{other}");
}

fn what_is_no_checkout_says_what_it_is(bench: &mut dyn CheckoutsBench) {
    bench.make(&widget("work/widget"));
    bench.dir("notes");
    bench.file("notes.txt");
    let arena = bench.arena().to_string();

    let relative = refused(bench, "work/widget");
    assert!(relative.contains("no absolute path"), "{relative}");
    assert!(relative.contains("`~`"), "{relative}");
    let missing = refused(bench, &at(bench, "nothing/here"));
    assert!(missing.starts_with("there is no "), "{missing}");
    assert!(missing.contains(&arena), "{missing}");
    let file = refused(bench, &at(bench, "notes.txt"));
    assert!(file.contains("is no directory"), "{file}");
    let plain = refused(bench, &at(bench, "notes"));
    assert!(plain.contains("is no git checkout"), "{plain}");
    assert!(plain.contains(&at(bench, "notes")), "{plain}");
    // The directory above a checkout is none.
    let above = refused(bench, &at(bench, "work"));
    assert!(above.contains("is no git checkout"), "{above}");
}

fn a_repository_without_a_remote_is_found_and_has_none(bench: &mut dyn CheckoutsBench) {
    bench.make(&Made {
        dir: "work/lonely".to_owned(),
        ..Made::default()
    });

    let found = look(bench, "work/lonely");

    assert_eq!(found.layout, Layout::Plain);
    assert_eq!(found.remotes, Vec::new());
    assert_eq!(found.remote(), None);
    assert_eq!((&found.base, found.base_from), (&None, BaseFrom::Nobody));
    // The name of its directory is all that names it.
    assert_eq!(
        found.key().map(|key| key.to_string()).ok().as_deref(),
        Some("lonely")
    );
}

fn a_look_changes_nothing(bench: &mut dyn CheckoutsBench) {
    let asks = bench.remote(Some("stable"));
    bench.make(&Made {
        remotes: pairs(&[("origin", &asks)]),
        head: None,
        remote_says: Some("stable".to_owned()),
        worktrees: words(&["work/widget-feature"]),
        signs: words(&["Cargo.toml"]),
        old: Some(MadeOld {
            in_bare: false,
            prefix: Some("wd".to_owned()),
            beads: Some(2),
        }),
        ..widget("work/widget")
    });
    bench.make(&Made {
        layout: Layout::BareWithWorktrees,
        worktrees: words(&["work/gadget/main"]),
        ..widget("work/gadget")
    });
    bench.dir("notes");
    let before = bench.ground();

    for below in ["work/widget", "work/widget-feature", "work/gadget"] {
        look(bench, below);
    }
    let _ = refused(bench, &at(bench, "notes"));
    let _ = refused(bench, &at(bench, "nothing"));

    assert_eq!(bench.ground(), before);
}

fn an_arena_that_cannot_be_asked_is_unreachable(bench: &mut dyn CheckoutsBench) {
    bench.make(&widget("work/widget"));
    let away = bench.away();

    let asked = bench.checkouts().look(&away, &at(bench, "work/widget"));

    match asked {
        Err(LookError::Unreachable { arena, .. }) => assert_eq!(arena, away),
        other => panic!("an arena nobody reaches answered: {other:?}"),
    }
}
