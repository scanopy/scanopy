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
        pending_daemon_id: None,
        first_scan_daemon_id: None,
        counts: SetupCounts {
            members: 1,
            sites: 1,
            ..Default::default()
        },
        has_tag_assignment: false,
        has_application_tag_assignment: false,
        has_client_tag: false,
        use_case: UseCase::InternalIt,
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

/// The first daemon, created and never connected, stays on the Open InstallDaemon step, which
/// names it and opens its troubleshooting over the Setup tab.
#[test]
fn a_never_connected_first_daemon_keeps_install_daemon_open_with_its_fix() {
    let mut ctx = ctx();
    let daemon_id = Uuid::new_v4();
    ctx.pending_daemon_id = Some(daemon_id);
    let [entry] = T::InstallDaemon.items(&ctx).try_into().unwrap();
    assert_eq!(entry.state, SetupItemState::Open);
    assert!(matches!(
        entry.item,
        SetupItem::InstallDaemon { pending_daemon_id: Some(d) } if d == daemon_id
    ));
    // Over Setup: the daemon has no Issue yet, so the Issues tab can be empty.
    assert_eq!(
        entry.fix_path,
        format!("?modal=daemon-troubleshoot&id={daemon_id}#setup")
    );
    assert_eq!(state(T::RunFirstScan, &ctx), Some(SetupItemState::Locked));
}

/// Gathering names the oldest never-connected daemon until any daemon connects or the step is
/// recorded, whatever state its install is in.
#[test]
fn the_pending_daemon_is_the_oldest_unconnected_until_one_connects() {
    use crate::server::daemons::r#impl::api::DaemonHealth;
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    for unconnected in DaemonHealth::iter().filter(|h| h.is_unconnected()) {
        assert_eq!(
            DaemonHealth::pending_first_daemon(
                false,
                [
                    (first, unconnected),
                    (second, DaemonHealth::AwaitingConnection)
                ]
            ),
            Some(first),
            "{unconnected:?}"
        );
    }
    for connected in DaemonHealth::iter().filter(|h| !h.is_unconnected()) {
        assert_eq!(
            DaemonHealth::pending_first_daemon(
                false,
                [
                    (first, DaemonHealth::AwaitingConnection),
                    (second, connected)
                ]
            ),
            None,
            "{connected:?}"
        );
    }
    assert_eq!(
        DaemonHealth::pending_first_daemon(true, [(first, DaemonHealth::AwaitingConnection)]),
        None
    );
}

/// The first server, in each state before it first runs, stays on the Open InstallServer step,
/// which leads to its setup dialog, the ServerHealth Issue's own fix. Once any server runs, no
/// server is pending.
#[test]
fn a_first_server_before_its_first_run_keeps_install_server_open_with_its_fix() {
    use crate::server::servers::r#impl::health::ServerHealth;
    let (older, newer) = (Uuid::new_v4(), Uuid::new_v4());
    let now = crate::server::shared::clock::now();
    let earlier = now - chrono::Duration::hours(1);
    for health in ServerHealth::iter().filter(|h| h.is_before_first_run()) {
        let pending = ServerHealth::pending_first_server(
            false,
            [
                (newer, now, ServerHealth::AwaitingConnection),
                (older, earlier, health),
            ],
        );
        assert_eq!(pending, Some(older), "{health:?}");
        let ctx = SetupContext {
            license_server: Some(LicenseServerFacts {
                expects_server: true,
                running: false,
                pending_server_id: pending,
            }),
            ..ctx()
        };
        let [entry] = T::InstallServer.items(&ctx).try_into().unwrap();
        assert_eq!(entry.state, SetupItemState::Open, "{health:?}");
        assert_eq!(entry.fix_path, server_setup_path(older), "{health:?}");
    }
    for ran in ServerHealth::iter().filter(|h| !h.is_before_first_run()) {
        assert_eq!(
            ServerHealth::pending_first_server(
                false,
                [
                    (older, earlier, ServerHealth::AwaitingConnection),
                    (newer, now, ran)
                ],
            ),
            None,
            "{ran:?}"
        );
    }
    assert_eq!(
        ServerHealth::pending_first_server(true, [(older, earlier, ServerHealth::Installing)]),
        None
    );
}

/// The contexts the lock invariant is checked over: each first step recorded or not, with and
/// without a pending daemon, on Cloud and self-hosted, as a license-plan org or not.
fn context_matrix() -> Vec<SetupContext> {
    let firsts = [T::InstallDaemon, T::RunFirstScan, T::OpenTopology];
    let mut out = Vec::new();
    for plan in BillingPlan::iter() {
        for mask in 0..(1u8 << firsts.len()) {
            for (pending, cloud, license) in
                itertools::iproduct!([false, true], [false, true], [false, true])
            {
                let done: Vec<T> = firsts
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, t)| *t)
                    .collect();
                let mut ctx = recorded(ctx(), &done);
                ctx.plan = plan;
                ctx.cloud = cloud;
                ctx.pending_daemon_id = pending.then(Uuid::new_v4);
                ctx.license_server = license.then_some(LicenseServerFacts {
                    expects_server: true,
                    running: false,
                    pending_server_id: pending.then(Uuid::new_v4),
                });
                out.push(ctx);
            }
        }
    }
    out
}

/// A Locked step always has its action above it: the step it follows is listed for the org and
/// isn't Done. So a list that isn't all Done always has an Open step.
#[test]
fn every_locked_step_follows_a_listed_open_step() {
    for ctx in context_matrix() {
        let list = super::super::service::SetupService::list(&ctx);
        for entry in &list {
            if entry.state != SetupItemState::Locked {
                continue;
            }
            let item_type = T::from(&entry.item);
            let after = item_type.after().expect("a Locked step follows a step");
            let after_entry = list.iter().find(|e| T::from(&e.item) == after);
            assert!(
                after_entry.is_some_and(|e| e.state != SetupItemState::Done),
                "{item_type:?} is Locked behind {after:?}, which isn't listed or is Done"
            );
        }
        if list.iter().any(|e| e.state != SetupItemState::Done) {
            assert!(
                list.iter().any(|e| e.state == SetupItemState::Open),
                "a list with steps left has none Open: {:?}",
                list.iter()
                    .map(|e| (T::from(&e.item), e.state))
                    .collect::<Vec<_>>()
            );
        }
    }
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
/// them, a license-plan org's server, its only step, and an MSP's client tags have their own
/// tests.
#[test]
fn a_setup_item_is_locked_then_open_then_done() {
    let cases = setup_cases();
    assert_eq!(
        cases.iter().map(|(t, ..)| *t).collect::<Vec<_>>(),
        T::iter()
            .filter(|t| !matches!(
                t,
                T::DependencyTutorial | T::Dependencies | T::InstallServer | T::ClientTags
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
/// until a server checks in or is marked running, then Done. A lapsed org lists the questions
/// alone, and no other org lists the server step.
#[test]
fn a_license_plan_org_on_cloud_lists_its_server_and_the_questions() {
    let license = |expects_server, running| SetupContext {
        license_server: Some(LicenseServerFacts {
            expects_server,
            running,
            pending_server_id: None,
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
        SetupItem::InstallDaemon {
            pending_daemon_id: None
        }
        .fix_path(false)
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

/// Only an MSP lists the ClientTags step, Open from the start and right after the first steps,
/// and it reads Done once the Client group holds a tag.
#[test]
fn an_msp_lists_client_tags_until_a_client_tag_exists() {
    for use_case in [UseCase::InternalIt, UseCase::Homelab, UseCase::Other] {
        let other = SetupContext { use_case, ..ctx() };
        assert_eq!(state(T::ClientTags, &other), None, "{use_case:?}");
    }

    let msp = SetupContext {
        use_case: UseCase::Msp,
        ..ctx()
    };
    assert_eq!(state(T::ClientTags, &msp), Some(SetupItemState::Open));
    let order: Vec<T> = crate::server::setup::service::SetupService::list(&msp)
        .iter()
        .map(|e| T::from(&e.item))
        .collect();
    let first_steps = order.iter().filter(|t| t.is_first_step()).count();
    assert_eq!(order.get(first_steps), Some(&T::ClientTags), "{order:?}");

    assert_eq!(
        state(T::ClientTags, &without_write(msp.clone(), Resource::Tag)),
        None
    );
    assert_eq!(
        state(T::ClientTags, &recorded(msp.clone(), &[T::ClientTags])),
        Some(SetupItemState::Done)
    );
    let named = SetupContext {
        has_client_tag: true,
        ..msp
    };
    assert_eq!(state(T::ClientTags, &named), Some(SetupItemState::Done));
}
