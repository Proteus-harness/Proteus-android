//! Local search only: the UI always selects an original Desktop-issued ID.
use crate::wire;
use std::collections::HashMap;

pub(crate) struct CatalogFilter<'a> {
    needle: String,
    group: Option<&'a str>,
    group_matches: bool,
    cached_groups: [Option<(&'a str, bool)>; 8],
    next_group: usize,
    ascii: [u8; 128],
}

// Model catalogs commonly contain short ASCII labels. Preserve the full
// Unicode fold for other labels without allocating for every common match.
fn folded_contains(text: &str, needle: &str, ascii: &mut [u8]) -> bool {
    if text.len() <= ascii.len() && text.is_ascii() {
        if !needle.is_ascii() {
            return false;
        }
        let buf = &mut ascii[..text.len()];
        buf.copy_from_slice(text.as_bytes());
        buf.make_ascii_lowercase();
        let needle = needle.as_bytes();
        if needle.is_empty() {
            return true;
        }
        buf.windows(needle.len())
            .any(|candidate| candidate == needle)
    } else {
        text.to_lowercase().contains(needle)
    }
}

impl<'a> CatalogFilter<'a> {
    pub fn new(query: &str) -> Self {
        Self {
            needle: query.trim().to_lowercase(),
            group: None,
            group_matches: false,
            cached_groups: [None; 8],
            next_group: 0,
            ascii: [0; 128],
        }
    }

    pub fn includes(&mut self, name: &str, group: Option<&'a str>) -> bool {
        if self.needle.is_empty() {
            return true;
        }
        // Preserve the adjacent-group fast path, but catalogs can alternate
        // providers. Reuse a few recent results for this pass without owning
        // the strings or growing storage with the catalog.
        if self.group != group {
            self.group = group;
            self.group_matches = group.is_some_and(|group| {
                if let Some((_, matches)) = self
                    .cached_groups
                    .iter()
                    .flatten()
                    .find(|(cached, _)| *cached == group)
                {
                    return *matches;
                }
                let matches = folded_contains(group, &self.needle, &mut self.ascii);
                self.cached_groups[self.next_group] = Some((group, matches));
                self.next_group = (self.next_group + 1) % self.cached_groups.len();
                matches
            });
        }
        self.group_matches || folded_contains(name, &self.needle, &mut self.ascii)
    }
}

/// The open model sheet can repaint many times during one search. Reuse
/// positions only within the exact visit/catalog/query that produced them.
#[derive(Default)]
pub(crate) struct ModelSearch {
    scope: Option<(u64, u64)>,
    query: String,
    hits: Vec<u16>,
}

impl ModelSearch {
    const MAX_CHOICES: usize = 4096;
    const MAX_QUERY_BYTES: usize = 256;

    pub(crate) fn matching<'a>(
        &'a mut self,
        scope: (u64, u64),
        query: &'a str,
        options: &'a [wire::SettingChoice],
    ) -> impl Iterator<Item = usize> + 'a {
        let query = query.trim();
        let cached = !query.is_empty()
            && query.len() <= Self::MAX_QUERY_BYTES
            && options.len() <= Self::MAX_CHOICES;
        let (hits, scan) = if cached {
            if self.scope != Some(scope) || self.query != query {
                let mut filter = CatalogFilter::new(query);
                self.hits.clear();
                self.hits.extend(options.iter().enumerate().filter_map(|(index, choice)| {
                    // Only catalogs of at most MAX_CHOICES can reach this path.
                    filter.includes(&choice.name, choice.group.as_deref()).then_some(index as u16)
                }));
                self.scope = Some(scope);
                self.query.clear();
                self.query.push_str(query);
            }
            (self.hits.as_slice(), &options[..0])
        } else {
            // Empty/oversize input remains supported without parking memory.
            if self.scope.is_some() {
                *self = Self::default();
            }
            (&[][..], options)
        };
        let mut filter = (!scan.is_empty()).then(|| CatalogFilter::new(query));
        hits.iter().copied().map(usize::from)
            .chain(scan.iter().enumerate().filter_map(move |(index, choice)| {
                filter.as_mut()?.includes(&choice.name, choice.group.as_deref()).then_some(index)
            }))
    }
}

// Cached only while the picker is open. Keep source positions, never
// copied labels or a new identity. A provider line addresses the first
// matching model it precedes, maintaining the existing filtering order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModelLine {
    Provider(u16),
    Choice(u16),
}

#[derive(Default)]
pub(crate) struct ModelProjection {
    cached: Option<PreparedModelRows>,
}

struct PreparedModelRows {
    view: (u64, u64),
    query: String,
    rows: std::rc::Rc<[ModelLine]>,
}

impl ModelProjection {
    pub(crate) const EAGER_ROWS: usize = 32;

    pub(crate) fn rows(
        &mut self,
        view: (u64, u64),
        query: &str,
        options: &[wire::SettingChoice],
    ) -> Option<(std::rc::Rc<[ModelLine]>, bool)> {
        let query = query.trim();
        // Keep the old path for small catalogs or a query/catalog outside
        // the compact plan budget. No persistent cache of arbitrary input.
        if !(Self::EAGER_ROWS + 1..=4_096).contains(&options.len()) || query.len() > 256 {
            *self = Self::default();
            return None;
        }
        if let Some(plan) = self.cached.as_ref()
            && plan.view == view
            && plan.query == query
        {
            return Some((plan.rows.clone(), false));
        }
        let mut result = Vec::new();
        let mut group = None;
        let mut filter = CatalogFilter::new(query);
        for (index, option) in options.iter().enumerate() {
            let provider = option.group.as_deref();
            if !filter.includes(&option.name, provider) {
                continue;
            }
            let index = index as u16; // window bounded above to 4,096
            if group != provider {
                group = provider;
                if provider.is_some() {
                    result.push(ModelLine::Provider(index));
                }
            }
            result.push(ModelLine::Choice(index));
        }
        let rows: std::rc::Rc<[ModelLine]> = result.into();
        self.cached = Some(PreparedModelRows { view, query: query.to_owned(), rows: rows.clone() });
        Some((rows, true))
    }
}

#[cfg(test)]
mod virtual_model_tests {
    use super::*;
    use std::rc::Rc;

    fn choice(i: usize, provider: Option<&str>) -> wire::SettingChoice {
        wire::SettingChoice {
            name: format!("Модель номер {i}"),
            value: format!("opaque-{i}"),
            group: provider.map(str::to_owned),
            description: None,
        }
    }

    #[test]
    fn cached_model_projection_preserves_original_indices_and_group_boundaries() {
        let values: Vec<_> = (0..64)
            .map(|i| choice(i, match i % 5 {
                0 | 1 => Some("Тестовый провайдер"),
                2 => None,
                _ => Some("Тот же отдельно"),
            })).collect();
        let mut plan = ModelProjection::default();
        let (all, built) = plan.rows((5, 7), "", &values).unwrap();
        assert!(built);
        assert_eq!(&all[..8], [
            ModelLine::Provider(0), ModelLine::Choice(0), ModelLine::Choice(1),
            ModelLine::Choice(2), ModelLine::Provider(3), ModelLine::Choice(3),
            ModelLine::Choice(4), ModelLine::Provider(5),
        ]);
        let (cached, changed) = plan.rows((5, 7), " ", &values).unwrap();
        assert!(!changed && Rc::ptr_eq(&cached, &all));
        let (hits, changed) = plan.rows((5, 7), " тЕсТоВыЙ ", &values).unwrap();
        assert!(changed);
        assert_eq!(hits[0], ModelLine::Provider(0));
        assert_eq!(hits.iter().filter(|r| matches!(r, ModelLine::Provider(_))).count(), 1);
        let ids: Vec<_> = hits.iter().filter_map(|r| match *r {
            ModelLine::Choice(i) => Some(i as usize), _ => None,
        }).collect();
        assert_eq!(ids, (0..64).filter(|i| i % 5 <= 1).collect::<Vec<_>>());
        let (revision, changed) = plan.rows((5, 8), "тЕсТоВыЙ", &values).unwrap();
        assert!(changed && !Rc::ptr_eq(&revision, &hits));
        let (visit, changed) = plan.rows((6, 8), "тЕсТоВыЙ", &values).unwrap();
        assert!(changed && !Rc::ptr_eq(&visit, &revision));
        assert!(plan.rows((6, 8), "", &values[..32]).is_none());
    }
}

#[cfg(test)]
mod model_filter_tests {
    use super::CatalogFilter;

    #[test]
    fn interleaved_provider_labels_do_not_change_model_search_results() {
        let mut search = CatalogFilter::new("  тЕсТ ");
        let provider = "Тестовый провайдер".to_string();
        let same_provider = provider.clone();
        for group in [provider.as_str(), same_provider.as_str()] {
            assert!(search.includes("ASCII model", Some(group)));
            assert!(!search.includes("ASCII model", Some("Другой провайдер")));
            assert!(search.includes("Это тест", Some("Другой провайдер")));
        }
    }

    #[test]
    fn model_positions_follow_the_exact_revision_query_and_visit() {
        use super::ModelSearch;
        use crate::wire::SettingChoice;
        let choice = |name: &str, group: &str| SettingChoice {
            group: Some(group.into()), value: name.into(), name: name.into(), description: None,
        };
        let mut options = vec![choice("Первый", "Локальные"), choice("GPT", "API"),
            choice("Локальный", "API")];
        let mut cache = ModelSearch::default();
        let mut search = |scope, q, values: &[SettingChoice]| cache.matching(scope, q, values).collect::<Vec<_>>();
        assert_eq!(search((1, 2), " лок ", &options), [0, 2]);
        assert_eq!(search((1, 2), "лок", &options), [0, 2]);
        assert_eq!(search((1, 2), "API", &options), [1, 2]);
        options.swap(0, 1);
        assert_eq!(search((1, 3), "API", &options), [0, 2]);
        options[0].group = Some("Cloud".into());
        assert_eq!(search((2, 3), "API", &options), [2]);
        assert_eq!(search((2, 3), "", &options), [0, 1, 2]);
        assert_eq!(cache.hits.capacity(), 0);

        let long_name = "агент".repeat(64);
        let long_opts = [choice(&long_name, "Local"), choice("Other", "API")];
        assert_eq!(cache.matching((2, 4), &long_name, &long_opts).collect::<Vec<_>>(), [0]);
        assert_eq!(cache.hits.capacity(), 0, "long search must not retain an index");

        let options = (0..ModelSearch::MAX_CHOICES + 1).map(|i| {
            choice(if i % 2 == 0 { "тест" } else { "другое" }, "API")
        }).collect::<Vec<_>>();
        let matching = cache.matching((3, 0), "тест", &options).collect::<Vec<_>>();
        assert_eq!(matching.first(), Some(&0));
        assert_eq!(matching.last(), Some(&ModelSearch::MAX_CHOICES));
        assert_eq!(cache.hits.capacity(), 0, "oversize catalog must not retain an index");
    }

    #[test]
    fn model_search_keeps_unicode_and_group_match_semantics() {
        let mut search = CatalogFilter::new("  тЕсТ ");
        assert!(search.includes("ASCII model", Some("Тестовый провайдер")));
        assert!(search.includes("Another model", Some("Тестовый провайдер")));
        assert!(!search.includes("OpenAI", Some("Other")));
        assert!(search.includes("Это тест", Some("Other")));

        let mut search = CatalogFilter::new("REVIEW");
        assert!(search.includes("GPT Preview", None));
        assert!(search.includes(&format!("{} Preview", "A".repeat(200)), None));
        assert!(!search.includes("GPT Stable", None));
    }
}

// Most runs and singletons need no separate list of indexes. Only a
// project that reappears after a different project owns an index buffer.
pub(crate) enum SessionGroup {
    Contiguous(std::ops::Range<usize>),
    Scattered(Vec<usize>),
}

impl SessionGroup {
    fn append(&mut self, index: usize) {
        match self {
            Self::Contiguous(range) if index == range.end => range.end += 1,
            Self::Contiguous(range) => {
                // Match the old vector's geometric capacity at this
                // size instead of growing a shifted series (e.g. 9, 18…).
                let capacity = (range.len() + 1).max(4).next_power_of_two();
                let mut indices = Vec::with_capacity(capacity);
                indices.extend(range.clone());
                indices.push(index);
                *self = Self::Scattered(indices);
            }
            Self::Scattered(indices) => indices.push(index),
        }
    }

    pub(crate) fn indexes(&self) -> impl Iterator<Item = usize> + '_ {
        let (range, indices): (_, Option<&[usize]>) = match self {
            Self::Contiguous(range) => (range.clone(), None),
            Self::Scattered(indices) => (0..indices.len(), Some(indices)),
        };
        range.map(move |i| indices.map_or(i, |rows| rows[i]))
    }
}

// A session drawer can borrow the same search data from either its local
// display card or a wire fixture without constructing temporary strings.
pub(crate) trait SessionRow {
    fn project(&self) -> uuid::Uuid;
    fn labels(&self) -> (&str, &str);
}

#[cfg(test)]
impl SessionRow for wire::Chat {
    fn project(&self) -> uuid::Uuid {
        self.project
    }

    fn labels(&self) -> (&str, &str) {
        (&self.title, &self.workspace)
    }
}

// The first appearance of a project determines its header and group order.
pub(crate) fn session_groups(chats: &[impl SessionRow]) -> Vec<SessionGroup> {
    let Some(first) = chats.first() else { return Vec::new() };
    let end = chats.iter().take_while(|chat| chat.project() == first.project()).count();
    let mut groups = vec![SessionGroup::Contiguous(0..end)];
    if end == chats.len() {
        return groups;
    }

    let mut positions = HashMap::from([(first.project(), 0)]);
    let mut current = (first.project(), 0);
    for (index, chat) in chats.iter().enumerate().skip(end) {
        if current.0 != chat.project() {
            current = (chat.project(), *positions.entry(chat.project()).or_insert_with(|| {
                groups.push(SessionGroup::Contiguous(index..index));
                groups.len() - 1
            }));
        }
        groups[current.1].append(index);
    }
    groups
}

/// Only one exact search in the open session drawer. The owner invalidates
/// this whenever the catalog is replaced or a displayed chat title changes.
#[derive(Default)]
pub(crate) struct SessionSearch {
    query: String,
    hits: Vec<u64>,
    count: usize,
}

pub(crate) enum SessionFilter<'cache, 'data> {
    All,
    Cached(&'cache [u64]),
    Fresh(CatalogFilter<'data>),
}

impl SessionSearch {
    const MIN_CHATS: usize = 64;
    const MAX_CHATS: usize = 4096;
    const MAX_QUERY_BYTES: usize = 256;

    pub(crate) fn invalidate(&mut self) {
        self.query.clear();
    }

    pub(crate) fn filter<'cache, 'data>(
        &'cache mut self,
        chats: &'data [impl SessionRow],
        groups: &[SessionGroup],
        query: &str,
    ) -> SessionFilter<'cache, 'data> {
        let query = query.trim();
        if query.is_empty() {
            *self = Self::default();
            return SessionFilter::All;
        }
        if query.len() > Self::MAX_QUERY_BYTES
            || !(Self::MIN_CHATS..=Self::MAX_CHATS).contains(&chats.len())
        {
            *self = Self::default();
            return SessionFilter::Fresh(CatalogFilter::new(query));
        }
        if self.query != query || self.count != chats.len() {
            self.query.clear();
            self.query.reserve_exact(query.len());
            self.query.push_str(query);
            self.count = chats.len();
            let words = chats.len().div_ceil(64);
            self.hits.clear();
            self.hits.reserve_exact(words);
            self.hits.resize(words, 0);
            let mut search = CatalogFilter::new(query);
            // Match in the same order as the drawer, so members of a
            // project reuse the existing workspace-folding shortcut.
            for index in groups.iter().flat_map(SessionGroup::indexes) {
                let chat = &chats[index];
                let (title, workspace) = chat.labels();
                if search.includes(title, Some(workspace)) {
                    self.hits[index / 64] |= 1 << (index % 64);
                }
            }
        }
        SessionFilter::Cached(&self.hits)
    }
}

impl<'data> SessionFilter<'_, 'data> {
    pub(crate) fn includes(&mut self, index: usize, chat: &'data impl SessionRow) -> bool {
        match self {
            Self::All => true,
            Self::Cached(hits) => hits[index / 64] & (1 << (index % 64)) != 0,
            Self::Fresh(search) => {
                let (title, workspace) = chat.labels();
                search.includes(title, Some(workspace))
            }
        }
    }
}

#[cfg(test)]
mod session_group_tests {
    use super::{SessionGroup, session_groups};
    use crate::wire;

    #[test]
    fn groups_use_project_identity_and_preserve_original_indexes() {
        let chats = [2u128, 1, 2, 3, 1]
            .into_iter()
            .enumerate()
            .map(|(i, project)| wire::Chat {
                id: format!("chat-{i}"),
                title: format!("Title {i}"),
                workspace: "same project title".into(),
                project: uuid::Uuid::from_u128(project),
                running: false,
                pending: 0,
                updated_at_ms: 0,
            })
            .collect::<Vec<_>>();
        let groups = session_groups(&chats);
        assert_eq!(groups.iter().map(|g| g.indexes().collect::<Vec<_>>()).collect::<Vec<_>>(),
            [vec![0, 2], vec![1, 4], vec![3]]);
        assert!(matches!(groups[2], SessionGroup::Contiguous(_)));
        assert!(matches!(groups[0], SessionGroup::Scattered(_)));

        let one_project = session_groups(&[chats[0].clone(), chats[2].clone()]);
        assert!(matches!(&one_project[..], [SessionGroup::Contiguous(range)] if *range == (0..2)));
        assert!(session_groups(&[] as &[wire::Chat]).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_by_chat_or_project_without_confusing_identical_titles() {
        let rows = [
            ("Проект А", "Ввод"),
            ("Тест", "Ввод"),
            ("Проект А", "Сборка"),
        ];
        for (query, expected) in [
            ("", vec![0, 1, 2]),
            ("ВВод", vec![0, 1]),
            (" проект а ", vec![0, 2]),
            ("тест", vec![1]),
            ("???", vec![]),
        ] {
            let mut filter = CatalogFilter::new(query);
            let hits: Vec<_> = rows
                .iter()
                .enumerate()
                .filter_map(|(i, (workspace, title))| {
                    filter.includes(title, Some(workspace)).then_some(i)
                })
                .collect();
            assert_eq!(hits, expected);
        }
    }
}

#[cfg(test)]
mod session_search_tests {
    use super::*;

    fn card(index: usize) -> wire::Chat {
        wire::Chat {
            id: format!("original-{index}"),
            title: if index % 4 == 0 { "Проверка".into() } else { format!("Сессия {index}") },
            workspace: if index % 9 == 0 { "Узел проверки".into() } else { "Одинаковый проект".into() },
            project: uuid::Uuid::from_u128((index % 17 + 1) as u128),
            running: false,
            pending: 0,
            updated_at_ms: index as u64,
        }
    }

    fn found<'data>(chats: &'data [wire::Chat], groups: &[SessionGroup], mut filter: SessionFilter<'_, 'data>) -> Vec<(usize, Vec<usize>)> {
        groups.iter().filter_map(|group| {
            let hits = group.indexes()
                .filter(|&i| filter.includes(i, &chats[i]))
                .collect::<Vec<_>>();
            hits.first().copied().map(|first| (first, hits))
        }).collect()
    }

    #[test]
    fn same_project_heading_order_and_original_rows_survive_cached_search() {
        let chats = (0..171).map(card).collect::<Vec<_>>();
        let groups = session_groups(&chats);
        let mut search = SessionSearch::default();
        for q in ["УзЕЛ", "проверка", "", "сессия 16", "  ПРОВерКа  ", "???"] {
            let original = found(&chats, &groups, SessionFilter::Fresh(CatalogFilter::new(q)));
            for _ in 0..3 {
                let cached = search.filter(&chats, &groups, q);
                if !q.is_empty() { assert!(matches!(cached, SessionFilter::Cached(_))); }
                assert_eq!(found(&chats, &groups, cached), original);
            }
        }
    }

    #[test]
    fn rightmost_bit_catalog_reorder_and_title_changes_do_not_keep_a_previous_hit() {
        let mut chats = (0..4096).map(card).collect::<Vec<_>>();
        chats[4095].title = "только здесь".into();
        let mut groups = session_groups(&chats);
        let mut search = SessionSearch::default();
        let q = "только здесь";
        let mut f = search.filter(&chats, &groups, q);
        assert!(f.includes(4095, &chats[4095]));
        assert!(!f.includes(4094, &chats[4094]));
        assert_eq!(search.hits.capacity(), 64);
        chats[4095].title.clear();
        chats[4094].title = q.into();
        search.invalidate();
        let f = search.filter(&chats, &groups, q);
        assert_eq!(found(&chats, &groups, f), [(4094, vec![4094])]);
        chats.swap(4094, 32);
        groups = session_groups(&chats);
        search.invalidate();
        let f = search.filter(&chats, &groups, q);
        assert_eq!(found(&chats, &groups, f), [(32, vec![32])]);
        chats.push(card(4096));
        groups = session_groups(&chats);
        let f = search.filter(&chats, &groups, q);
        assert!(matches!(f, SessionFilter::Fresh(_)));
        assert_eq!(search.hits.capacity(), 0);
    }

    #[test]
    fn short_catalog_long_query_and_blank_query_never_keep_an_index() {
        let chats = (0..64).map(card).collect::<Vec<_>>();
        let g = session_groups(&chats);
        let mut search = SessionSearch::default();
        let q = "ь".repeat(129);
        assert!(matches!(search.filter(&chats, &g, &q), SessionFilter::Fresh(_)));
        assert!(matches!(search.filter(&chats, &g, "   "), SessionFilter::All));
        assert!(matches!(search.filter(&chats[..63], &session_groups(&chats[..63]), "сессия"), SessionFilter::Fresh(_)));
        assert!(search.hits.is_empty());
    }
}
