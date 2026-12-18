use crate::model::{ConnectionProfile, HostStatus, LatencyState};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortField {
    #[default]
    FavoriteThenName,
    Name,
    Host,
    Recent,
    UseCount,
    Latency,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortOrder {
    #[default]
    Asc,
    Desc,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    All,
    HideOffline,
    OnlineOnly,
    OfflineOnly,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SidebarFilter {
    #[default]
    All,
    Favorites,
    Recent,
    Group(String),
    Tag(String),
    Ungrouped,
}

pub fn matches_query(profile: &ConnectionProfile, query: &str) -> bool {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return true;
    }
    let haystacks = [
        profile.name.as_str(),
        profile.host.as_str(),
        profile.username.as_str(),
        profile.domain.as_str(),
        profile.notes.as_str(),
    ];
    for term in q.split_whitespace() {
        let in_fields = haystacks
            .iter()
            .any(|field| field.to_ascii_lowercase().contains(term));
        let in_tags = profile
            .tags
            .iter()
            .any(|t| t.to_ascii_lowercase().contains(term));
        let port_match = profile.port.to_string().contains(term);
        if !(in_fields || in_tags || port_match) {
            return false;
        }
    }
    true
}

pub fn matches_sidebar(profile: &ConnectionProfile, filter: &SidebarFilter) -> bool {
    match filter {
        SidebarFilter::All => true,
        SidebarFilter::Favorites => profile.favorite,
        SidebarFilter::Recent => profile.last_connected_unix.is_some(),
        SidebarFilter::Group(gid) => profile.group_id.as_deref() == Some(gid.as_str()),
        SidebarFilter::Tag(tag) => profile.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)),
        SidebarFilter::Ungrouped => profile.group_id.is_none(),
    }
}

pub fn matches_status(
    profile_id: &str,
    statuses: &HashMap<String, HostStatus>,
    status_filter: StatusFilter,
) -> bool {
    let lat = statuses
        .get(profile_id)
        .map_or(LatencyState::Unknown, |s| s.latency);
    match status_filter {
        StatusFilter::All => true,
        StatusFilter::HideOffline => lat != LatencyState::Offline,
        StatusFilter::OnlineOnly => matches!(lat, LatencyState::Online(_)),
        StatusFilter::OfflineOnly => lat == LatencyState::Offline,
    }
}

pub fn filter_and_sort<'a>(
    profiles: &'a [ConnectionProfile],
    statuses: &HashMap<String, HostStatus>,
    sidebar: &SidebarFilter,
    status_filter: StatusFilter,
    query: &str,
    sort_field: SortField,
    sort_order: SortOrder,
) -> Vec<&'a ConnectionProfile> {
    let mut items: Vec<&ConnectionProfile> = profiles
        .iter()
        .filter(|p| {
            matches_sidebar(p, sidebar)
                && matches_status(&p.id, statuses, status_filter)
                && matches_query(p, query)
        })
        .collect();

    items.sort_by(|a, b| {
        let ord = match sort_field {
            SortField::FavoriteThenName => b
                .favorite
                .cmp(&a.favorite)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
            SortField::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortField::Host => a
                .host
                .to_ascii_lowercase()
                .cmp(&b.host.to_ascii_lowercase())
                .then_with(|| a.port.cmp(&b.port)),
            SortField::Recent => b
                .last_connected_unix
                .unwrap_or(0)
                .cmp(&a.last_connected_unix.unwrap_or(0))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
            SortField::UseCount => b
                .use_count
                .cmp(&a.use_count)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
            SortField::Latency => {
                let lat = |id: &str| match statuses.get(id).map(|s| s.latency) {
                    Some(LatencyState::Online(ms)) => ms,
                    Some(LatencyState::Checking) => u32::MAX - 2,
                    Some(LatencyState::Unknown) | None => u32::MAX - 1,
                    Some(LatencyState::Offline) => u32::MAX,
                };
                lat(&a.id).cmp(&lat(&b.id))
            }
        };
        match sort_order {
            SortOrder::Asc => ord,
            SortOrder::Desc => ord.reverse(),
        }
    });
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_filtering_works() {
        let p1 = ConnectionProfile::new("1", "OnlineSrv", "10.0.0.1");
        let p2 = ConnectionProfile::new("2", "OfflineSrv", "10.0.0.2");
        let p3 = ConnectionProfile::new("3", "UnknownSrv", "10.0.0.3");
        let profiles = vec![p1, p2, p3];

        let mut statuses = HashMap::new();
        statuses.insert(
            "1".into(),
            HostStatus {
                latency: LatencyState::Online(12),
                checked_at_unix: None,
            },
        );
        statuses.insert(
            "2".into(),
            HostStatus {
                latency: LatencyState::Offline,
                checked_at_unix: None,
            },
        );

        let online = filter_and_sort(
            &profiles,
            &statuses,
            &SidebarFilter::All,
            StatusFilter::OnlineOnly,
            "",
            SortField::Name,
            SortOrder::Asc,
        );
        assert_eq!(online.len(), 1);
        assert_eq!(online[0].id, "1");

        let offline = filter_and_sort(
            &profiles,
            &statuses,
            &SidebarFilter::All,
            StatusFilter::OfflineOnly,
            "",
            SortField::Name,
            SortOrder::Asc,
        );
        assert_eq!(offline.len(), 1);
        assert_eq!(offline[0].id, "2");

        let hide_off = filter_and_sort(
            &profiles,
            &statuses,
            &SidebarFilter::All,
            StatusFilter::HideOffline,
            "",
            SortField::Name,
            SortOrder::Asc,
        );
        assert_eq!(hide_off.len(), 2);
    }
}
