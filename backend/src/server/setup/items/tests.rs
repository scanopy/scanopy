//! Each step's condition, tested from a hand-built [`SetupContext`].

use super::*;
use crate::server::billing::plans::{get_enterprise_plan, get_free_plan};
use SetupItemDiscriminants as T;
use strum::IntoEnumIterator;

/// An org on a plan with every feature, whose user may write everything, with one site, nothing
/// recorded and nothing found.
fn ctx() -> SetupContext {
    SetupContext {
        recorded: HashSet::new(),
        has_daemon_awaiting_connection: false,
        first_scan_daemon_id: None,
        counts: SetupCounts {
            members: 1,
            sites: 1,
            ..Default::default()
        },
        has_tag_assignment: false,
        has_application_tag_assignment: false,
        plan: get_enterprise_plan(),
        cloud: true,
        intents: Vec::new(),
        can_write: Some(Resource::iter().collect()),
        license_server: None,
    }
}

fn recorded(mut ctx: SetupContext, types: &[T]) -> SetupContext {
    ctx.recorded.extend(types.iter().copied());
    ctx
}

fn without_write(mut ctx: SetupContext, resource: Resource) -> SetupContext {
    if let Some(writable) = ctx.can_write.as_mut() {
        writable.remove(&resource);
    }
    ctx
}

fn count(item_type: T, ctx: &SetupContext) -> usize {
    item_type.items(ctx).len()
}

fn items(item_type: T, ctx: &SetupContext) -> Vec<SetupItem> {
    item_type.items(ctx).into_iter().map(|e| e.item).collect()
}

/// The state of a type's one entry, `None` when it doesn't apply.
fn state(item_type: T, ctx: &SetupContext) -> Option<SetupItemState> {
    match item_type.items(ctx).as_slice() {
        [] => None,
        [entry] => Some(entry.state),
        entries => panic!("{item_type:?} listed {} entries", entries.len()),
    }
}

/// A daemon created and never connected is an AwaitingConnection Issue, and InstallDaemon waits
/// behind it.
#[test]
fn a_never_connected_daemon_locks_install_daemon() {
    let mut ctx = ctx();
    assert_eq!(state(T::InstallDaemon, &ctx), Some(SetupItemState::Open));

    ctx.has_daemon_awaiting_connection = true;
    assert_eq!(state(T::InstallDaemon, &ctx), Some(SetupItemState::Locked));

    ctx.has_daemon_awaiting_connection = false;
    let ctx = recorded(ctx, &[T::InstallDaemon]);
    assert_eq!(state(T::InstallDaemon, &ctx), Some(SetupItemState::Done));
}

#[test]
fn run_first_scan_opens_at_the_first_connection_and_names_the_daemon() {
    let mut ctx = ctx();
    assert_eq!(state(T::RunFirstScan, &ctx), Some(SetupItemState::Locked));

    let daemon_id = Uuid::new_v4();
    ctx.first_scan_daemon_id = Some(daemon_id);
    let ctx = recorded(ctx, &[T::InstallDaemon]);
    assert_eq!(state(T::RunFirstScan, &ctx), Some(SetupItemState::Open));
    assert!(matches!(
        items(T::RunFirstScan, &ctx).as_slice(),
        [SetupItem::RunFirstScan { daemon_id: Some(d) }] if *d == daemon_id
    ));
    assert_eq!(
        state(T::RunFirstScan, &recorded(ctx, &[T::RunFirstScan])),
        Some(SetupItemState::Done)
    );
}

/// Each type's prerequisite, and the context where its rows show it done. A type the rows can't
/// show is done only once recorded.
fn setup_cases() -> Vec<(T, Option<T>, Option<SetupContext>)> {
    let base = ctx();
    let with = |change: &dyn Fn(&mut SetupContext)| {
        let mut ctx = base.clone();
        change(&mut ctx);
        Some(ctx)
    };
    vec![
        (T::InstallDaemon, None, None),
        (T::RunFirstScan, Some(T::InstallDaemon), None),
        (T::OpenTopology, Some(T::RunFirstScan), None),
        (T::AnswerReferralSource, None, None),
        (T::AnswerProfile, None, None),
        (T::ExploreViews, Some(T::OpenTopology), None),
        (
            T::ApplicationTags,
            Some(T::OpenTopology),
            with(&|c| c.has_application_tag_assignment = true),
        ),
        (
            T::Tags,
            Some(T::RunFirstScan),
            with(&|c| c.has_tag_assignment = true),
        ),
        (T::InviteTeam, None, with(&|c| c.counts.pending_invites = 1)),
        (T::MultiSite, None, with(&|c| c.counts.sites = 2)),
        (
            T::ApiKeys,
            Some(T::RunFirstScan),
            with(&|c| c.counts.user_api_keys = 1),
        ),
        (
            T::Share,
            Some(T::OpenTopology),
            with(&|c| c.counts.shares = 1),
        ),
    ]
}

/// Every type is Locked until its prerequisite is recorded, then Open, then Done once recorded or
/// once the rows show it done, whatever its prerequisite. The dependency pair, one row between
/// them, and a license-plan org's server, its only step, have their own tests.
#[test]
fn a_setup_item_is_locked_then_open_then_done() {
    let cases = setup_cases();
    assert_eq!(
        cases.iter().map(|(t, ..)| *t).collect::<Vec<_>>(),
        T::iter()
            .filter(|t| !matches!(
                t,
                T::DependencyTutorial | T::Dependencies | T::InstallServer
            ))
            .collect::<Vec<_>>(),
        "every type has a case"
    );
    for (item_type, prerequisite, live_done) in cases {
        let ready = recorded(ctx(), &prerequisite.into_iter().collect::<Vec<_>>());
        if prerequisite.is_some() {
            assert_eq!(
                state(item_type, &ctx()),
                Some(SetupItemState::Locked),
                "{item_type:?}"
            );
        }
        assert_eq!(
            state(item_type, &ready),
            Some(SetupItemState::Open),
            "{item_type:?}"
        );
        assert_eq!(
            state(item_type, &recorded(ctx(), &[item_type])),
            Some(SetupItemState::Done),
            "{item_type:?} recorded"
        );
        assert!(!item_type.live_done(&ctx()), "{item_type:?}");
        if let Some(live_done) = live_done {
            assert!(item_type.live_done(&live_done), "{item_type:?}");
            assert_eq!(
                state(item_type, &live_done),
                Some(SetupItemState::Done),
                "{item_type:?} done in the rows"
            );
        }
    }
}

/// The dependency tutorial and the step it unlocks are one row: the tutorial, Locked then Open,
/// until it is done, then the step. A dependency made first completes both.
#[test]
fn the_dependency_pair_is_one_row() {
    let pair = |ctx: &SetupContext| -> Vec<(T, SetupItemState)> {
        [T::DependencyTutorial, T::Dependencies]
            .into_iter()
            .flat_map(|t| t.items(ctx).into_iter().map(move |e| (t, e.state)))
            .collect()
    };
    let mut with_dependency = recorded(ctx(), &[T::OpenTopology]);
    with_dependency.counts.dependencies = 1;
    for (context, expected) in [
        (ctx(), (T::DependencyTutorial, SetupItemState::Locked)),
        (
            recorded(ctx(), &[T::OpenTopology]),
            (T::DependencyTutorial, SetupItemState::Open),
        ),
        (
            recorded(ctx(), &[T::OpenTopology, T::DependencyTutorial]),
            (T::Dependencies, SetupItemState::Open),
        ),
        (with_dependency, (T::Dependencies, SetupItemState::Done)),
    ] {
        assert_eq!(pair(&context), vec![expected]);
    }
}

/// A step that needs a write is left out for a user without it. The sweep, with no user, passes
/// every write check.
#[test]
fn a_setup_item_needing_a_write_is_left_out_without_it() {
    for (item_type, resource) in [
        (T::ApplicationTags, Resource::Tag),
        (T::Tags, Resource::Tag),
        (T::DependencyTutorial, Resource::Dependency),
        (T::InviteTeam, Resource::Member),
        (T::MultiSite, Resource::NewSite),
        (T::Share, Resource::Share),
    ] {
        let scanned = recorded(ctx(), &[T::RunFirstScan]);
        assert_eq!(
            count(item_type, &without_write(scanned.clone(), resource)),
            0,
            "{item_type:?}"
        );
        let mut sweep = scanned;
        sweep.can_write = None;
        assert_eq!(count(item_type, &sweep), 1, "{item_type:?} in the sweep");
    }
}

/// Free holds one seat and one site and lacks tags, the API, sharing and the topology views.
/// Dependencies are mapped on the topology, so their steps are left out with it.
/// The questions are asked on Cloud only.
#[test]
fn a_setup_item_outside_the_plan_or_deployment_is_left_out() {
    let mut free = ctx();
    free.plan = get_free_plan();
    for item_type in [
        T::InviteTeam,
        T::MultiSite,
        T::ApiKeys,
        T::Share,
        T::Tags,
        T::ApplicationTags,
        T::OpenTopology,
        T::ExploreViews,
        T::DependencyTutorial,
    ] {
        assert_eq!(count(item_type, &free), 0, "{item_type:?}");
    }
    // The step the tutorial unlocks stays out too, once the tutorial is done.
    free.recorded.insert(T::DependencyTutorial);
    assert_eq!(count(T::Dependencies, &free), 0);
    let mut self_hosted = ctx();
    self_hosted.cloud = false;
    assert_eq!(count(T::AnswerReferralSource, &self_hosted), 0);
    assert_eq!(count(T::AnswerProfile, &self_hosted), 0);
}

/// The sweep reports Open first steps only: a first step Locked or Done, and every later step,
/// is never reported.
#[test]
fn only_open_first_steps_alert_when_stuck() {
    let alerting = |ctx: &SetupContext| -> Vec<T> {
        T::iter()
            .flat_map(|t| t.items(ctx))
            .filter(|e| e.alerts_when_stuck)
            .map(|e| T::from(&e.item))
            .collect()
    };
    assert_eq!(alerting(&ctx()), [T::InstallDaemon]);
    let ctx = recorded(ctx(), &[T::InstallDaemon]);
    assert_eq!(alerting(&ctx), [T::RunFirstScan]);
}

fn listed(ctx: &SetupContext) -> Vec<T> {
    crate::server::setup::service::SetupService::list(ctx)
        .iter()
        .map(|entry| T::from(&entry.item))
        .collect()
}

/// An intent moves the steps it names to just after the first steps, and the list keeps
/// every entry and its lock. With no intents the list keeps declaration order.
#[test]
fn intents_move_their_steps_up_without_unlocking_them() {
    let base = recorded(ctx(), &[T::InstallDaemon, T::RunFirstScan]);
    let unordered = listed(&base);
    assert!(
        unordered.windows(2).all(
            |pair| T::iter().position(|t| t == pair[0]) <= T::iter().position(|t| t == pair[1])
        ),
        "{unordered:?}"
    );

    for intent in SignupIntent::iter() {
        let mut with_intent = base.clone();
        with_intent.intents = vec![intent];
        let ordered = listed(&with_intent);

        let mut sorted_back = ordered.clone();
        sorted_back.sort_by_key(|t| T::iter().position(|d| d == *t));
        let mut expected = unordered.clone();
        expected.sort_by_key(|t| T::iter().position(|d| d == *t));
        assert_eq!(
            sorted_back, expected,
            "{intent:?} dropped or added an entry"
        );

        let after_topology = ordered
            .iter()
            .position(|t| *t == T::OpenTopology)
            .map(|i| i + 1);
        let named: Vec<T> = ordered
            .iter()
            .copied()
            .filter(|t| intent.setup_items().contains(t))
            .collect();
        if let (Some(start), false) = (after_topology, named.is_empty()) {
            assert_eq!(ordered[start..start + named.len()], named[..], "{intent:?}");
        }
    }

    // The dependency tutorial moves up but stays locked until the topology is opened.
    let mut applications = base.clone();
    applications.intents = vec![SignupIntent::ApplicationDependencies];
    let entries = crate::server::setup::service::SetupService::list(&applications);
    let tutorial = entries
        .iter()
        .find(|e| T::from(&e.item) == T::DependencyTutorial)
        .expect("listed");
    assert_eq!(tutorial.state, SetupItemState::Locked);
}

/// A license-plan org on Scanopy Cloud lists its server and the two questions: the server Open
/// until a server checks in with its key, then Done. An air-gapped key, which never checks in,
/// lists the questions alone, and no other org lists the server step.
#[test]
fn a_license_plan_org_on_cloud_lists_its_server_and_the_questions() {
    let license = |expects_check_ins, checked_in| SetupContext {
        license_server: Some(LicenseServerFacts {
            expects_check_ins,
            checked_in,
        }),
        ..ctx()
    };
    let listed = |ctx: &SetupContext| -> Vec<(T, SetupItemState)> {
        T::iter()
            .flat_map(|t| t.items(ctx))
            .map(|e| (T::from(&e.item), e.state))
            .collect()
    };
    let questions = [
        (T::AnswerReferralSource, SetupItemState::Open),
        (T::AnswerProfile, SetupItemState::Open),
    ];

    assert_eq!(
        listed(&license(true, false)),
        [
            [(T::InstallServer, SetupItemState::Open)].as_slice(),
            &questions
        ]
        .concat()
    );
    assert_eq!(
        listed(&license(true, true)),
        [
            [(T::InstallServer, SetupItemState::Done)].as_slice(),
            &questions
        ]
        .concat()
    );
    assert!(T::InstallServer.live_done(&license(true, true)));
    assert_eq!(listed(&license(false, false)), questions);
    assert_eq!(state(T::InstallServer, &ctx()), None);
}

/// Every fix path is a query and fragment relative to the app's root, so the Setup digest can put
/// it after the server's public URL and the app can follow it in place.
#[test]
fn every_fix_path_is_relative_to_the_app_root() {
    let base = url::Url::parse("https://scanopy.example/").unwrap();
    for item_type in T::iter() {
        for path in item_type.sample_fix_paths() {
            assert!(
                path.starts_with('?') || path.starts_with('#'),
                "{item_type:?}: {path} names more than a query and fragment"
            );
            let url = base.join(&path).unwrap();
            assert_eq!(url.path(), "/", "{item_type:?}: {path}");
            assert!(
                url.query_pairs()
                    .all(|(key, value)| !key.is_empty() && !value.is_empty()),
                "{item_type:?}: {path} has an empty param"
            );
            if let Some(fragment) = url.fragment() {
                assert!(
                    !fragment.is_empty(),
                    "{item_type:?}: {path} has an empty tab"
                );
            }
        }
    }
}

/// A RunFirstScan row whose daemon has been deleted leads to installing a daemon, and one with its
/// daemon leads somewhere that names it.
#[test]
fn run_first_scan_without_its_daemon_leads_to_installing_one() {
    let daemon_id = Uuid::new_v4();
    let with = SetupItem::RunFirstScan {
        daemon_id: Some(daemon_id),
    };
    let without = SetupItem::RunFirstScan { daemon_id: None };
    assert_eq!(
        without.fix_path(false),
        SetupItem::InstallDaemon.fix_path(false)
    );
    assert!(with.fix_path(false).contains(&daemon_id.to_string()));
}

/// The dependency steps open the view the org's services are grouped on: Application once
/// application tags are done, and another view before.
#[test]
fn the_dependency_row_follows_application_tags() {
    let view = |ctx: &SetupContext| -> Option<String> {
        let entries: Vec<SetupListEntry> = [T::DependencyTutorial, T::Dependencies]
            .into_iter()
            .flat_map(|t| t.items(ctx))
            .collect();
        let [entry] = entries.as_slice() else {
            panic!("the dependency pair listed {} rows", entries.len());
        };
        let url = url::Url::parse("https://scanopy.example/")
            .unwrap()
            .join(&entry.fix_path)
            .unwrap();
        url.query_pairs()
            .find(|(key, _)| key == "view")
            .map(|(_, value)| value.into_owned())
    };
    let application: &'static str = TopologyView::Application.into();
    let before = recorded(ctx(), &[T::OpenTopology]);
    let after = recorded(ctx(), &[T::OpenTopology, T::ApplicationTags]);
    assert_ne!(view(&before).as_deref(), Some(application));
    assert_eq!(view(&after).as_deref(), Some(application));
}
