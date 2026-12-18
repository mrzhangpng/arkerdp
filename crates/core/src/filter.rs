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

pub fn filter_and_sort<'a>(
    profiles: &'a [ConnectionProfile],
    statuses: &HashMap<String, HostStatus>,
    sidebar: &SidebarFilter,
    query: &str,
    sort_field: SortField,
    sort_order: SortOrder,
) -> Vec<&'a ConnectionProfile> {
    let mut items: Vec<&ConnectionProfile> = profiles
        .iter()
        .filter(|p| matches_sidebar(p, sidebar) && matches_query(p, query))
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
