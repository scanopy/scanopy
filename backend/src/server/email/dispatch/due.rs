//! When each scheduled email is due, as pure functions of state the pass read, so the rules
//! unit-test without a database. The Issue alert's rule is `issues::sweep::stuck`, and the Issue
//! digest's is `issues::email::digest_due`.

use chrono::{DateTime, Duration, Utc};

use crate::server::{
    organizations::r#impl::base::LimitNotificationLevel,
    release_notes::terms::TermsUpdate,
    setup::types::{SetupItemDiscriminants, SetupItemState, SetupListEntry},
    users::r#impl::base::User,
};

/// How old an org is before its first Setup digest.
const SETUP_DIGEST_AFTER: Duration = Duration::days(2);

/// How long after one Setup digest the next is due.
const SETUP_DIGEST_EVERY: Duration = Duration::days(7);

/// The steps the Setup digest lists, in list order: each Open step that isn't a question, of
/// rank 1 ([`SetupContext::list_rank`]), or of rank 2 when no rank 1 step is Open. Locked steps
/// wait on another, and dismissed steps read as Done.
///
/// [`SetupContext::list_rank`]: crate::server::setup::items::SetupContext::list_rank
pub fn setup_steps(
    entries: &[SetupListEntry],
    rank: impl Fn(SetupItemDiscriminants) -> u8,
) -> Vec<&SetupListEntry> {
    let open: Vec<(&SetupListEntry, u8)> = entries
        .iter()
        .filter(|entry| entry.state == SetupItemState::Open)
        .map(|entry| (entry, SetupItemDiscriminants::from(&entry.item)))
        .filter(|(_, item_type)| !item_type.is_question())
        .map(|(entry, item_type)| (entry, rank(item_type)))
        .collect();
    let top = if open.iter().any(|(_, rank)| *rank == 1) {
        1
    } else {
        2
    };
    open.into_iter()
        .filter(|(_, rank)| *rank == top)
        .map(|(entry, _)| entry)
        .collect()
}

/// Whether the Setup digest is due at `now` for an org created at `created_at`, listing `steps`:
/// the org is two days old, a step qualifies, and none has gone out or the last went out a week
/// ago or longer.
pub fn setup_digest_due(
    created_at: DateTime<Utc>,
    sent_at: Option<DateTime<Utc>>,
    steps: usize,
    now: DateTime<Utc>,
) -> bool {
    steps > 0
        && now - created_at >= SETUP_DIGEST_AFTER
        && sent_at.is_none_or(|at| now - at >= SETUP_DIGEST_EVERY)
}

/// How far `count` is into `limit`: Reached at the limit, Approaching from 80% of it. A limit of
/// one or less is always at capacity, so it reads None and sends nothing.
pub fn limit_level(count: u64, limit: Option<u64>) -> LimitNotificationLevel {
    let Some(limit) = limit.filter(|limit| *limit > 1) else {
        return LimitNotificationLevel::None;
    };
    if count >= limit {
        LimitNotificationLevel::Reached
    } else if count >= (limit as f64 * 0.8) as u64 {
        LimitNotificationLevel::Approaching
    } else {
        LimitNotificationLevel::None
    }
}

/// Whether `user` is due notice of `update`: their address is verified, they signed up before it
/// takes effect, and they haven't been sent it or a later one.
pub fn terms_due(user: &User, update: &TermsUpdate) -> bool {
    user.base.email_verified
        && user.created_at.date_naive() < update.effective
        && user
            .base
            .terms_notice_version
            .is_none_or(|sent| sent < update.effective)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::{
        release_notes::terms::{
            TermsCatalog,
            tests::{d, terms_file},
        },
        shared::storage::traits::Storable,
        users::r#impl::base::UserBase,
    };

    fn entry(item_type: SetupItemDiscriminants, state: SetupItemState) -> SetupListEntry {
        let item = item_type
            .sample_items()
            .into_iter()
            .next()
            .expect("every type has a sample");
        SetupListEntry::new(item, state, String::new())
    }

    fn listed(
        entries: &[SetupListEntry],
        rank: impl Fn(SetupItemDiscriminants) -> u8,
    ) -> Vec<SetupItemDiscriminants> {
        setup_steps(entries, rank)
            .into_iter()
            .map(|entry| SetupItemDiscriminants::from(&entry.item))
            .collect()
    }

    /// Ranked as the Setup tab ranks an org whose intents name Tags.
    fn rank(item_type: SetupItemDiscriminants) -> u8 {
        use SetupItemDiscriminants as T;
        match item_type {
            T::InstallServer | T::InstallDaemon | T::RunFirstScan | T::OpenTopology => 1,
            T::Tags | T::InviteTeam => 2,
            _ => 3,
        }
    }

    /// The digest lists Open steps only: not Locked, not Done or dismissed, and no question.
    #[test]
    fn locked_done_and_question_steps_are_left_out() {
        use SetupItemDiscriminants as T;
        use SetupItemState::*;
        let entries = [
            entry(T::InstallDaemon, Done),
            entry(T::RunFirstScan, Open),
            entry(T::OpenTopology, Locked),
            entry(T::AnswerProfile, Open),
        ];
        assert_eq!(listed(&entries, rank), [T::RunFirstScan]);
    }

    /// The steps the intents name are listed only once no first step is open, and the rest
    /// never are.
    #[test]
    fn rank_two_waits_for_the_first_steps() {
        use SetupItemDiscriminants as T;
        use SetupItemState::*;
        let mut entries = vec![
            entry(T::OpenTopology, Open),
            entry(T::Tags, Open),
            entry(T::InviteTeam, Done),
            entry(T::Share, Open),
        ];
        assert_eq!(listed(&entries, rank), [T::OpenTopology]);
        entries[0].state = Done;
        assert_eq!(listed(&entries, rank), [T::Tags]);
        entries[1].state = Done;
        assert!(listed(&entries, rank).is_empty());
    }

    /// A license-plan org on Scanopy Cloud lists InstallServer and the questions, so its digest
    /// lists InstallServer alone.
    #[test]
    fn a_license_org_lists_its_server_only() {
        use SetupItemDiscriminants as T;
        use SetupItemState::*;
        let entries = [
            entry(T::InstallServer, Open),
            entry(T::AnswerReferralSource, Open),
            entry(T::AnswerProfile, Open),
        ];
        assert_eq!(listed(&entries, rank), [T::InstallServer]);
    }

    /// Day one isn't due, day two is, the next waits a week, and nothing goes with no step
    /// listed.
    #[test]
    fn the_setup_digest_is_weekly_from_day_two() {
        let created = crate::server::shared::clock::now() - Duration::days(30);
        let day = |n: i64| created + Duration::days(n);
        assert!(!setup_digest_due(created, None, 1, day(1)));
        assert!(setup_digest_due(created, None, 1, day(2)));
        assert!(!setup_digest_due(created, Some(day(2)), 1, day(8)));
        assert!(setup_digest_due(created, Some(day(2)), 1, day(9)));
        assert!(!setup_digest_due(created, Some(day(2)), 0, day(20)));
    }

    #[test]
    fn limit_levels_start_at_eighty_percent() {
        assert_eq!(limit_level(7, Some(10)), LimitNotificationLevel::None);
        assert_eq!(
            limit_level(8, Some(10)),
            LimitNotificationLevel::Approaching
        );
        assert_eq!(limit_level(12, Some(10)), LimitNotificationLevel::Reached);
        assert_eq!(limit_level(5, Some(1)), LimitNotificationLevel::None);
        assert_eq!(limit_level(5, None), LimitNotificationLevel::None);
    }

    fn user(created: &str, verified: bool, notified: Option<&str>) -> User {
        let mut user = User::new(UserBase {
            email_verified: verified,
            terms_notice_version: notified.map(d),
            ..UserBase::default()
        });
        user.created_at = d(created).and_hms_opt(12, 0, 0).unwrap().and_utc();
        user
    }

    /// Notice goes to verified users who signed up before the update and haven't been sent it or
    /// a later one.
    #[test]
    fn only_verified_users_from_before_the_update_who_lack_it_are_due() {
        let catalog = TermsCatalog::from_files([terms_file("2026-12-01", "2026-10-20")]);
        let update = catalog.sending_on(d("2026-10-25"))[0];
        assert!(terms_due(&user("2026-01-01", true, None), update));
        assert!(!terms_due(&user("2026-01-01", false, None), update));
        assert!(!terms_due(&user("2026-12-01", true, None), update));
        assert!(!terms_due(
            &user("2026-01-01", true, Some("2026-12-01")),
            update
        ));
        assert!(!terms_due(
            &user("2026-01-01", true, Some("2027-02-01")),
            update
        ));
    }
}
