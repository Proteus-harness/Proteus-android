//! Local search only: the UI always selects an original Desktop-issued ID.
use crate::wire;
use std::collections::{HashMap, hash_map::Entry};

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
    if let [byte] = needle.as_bytes()
        && text.len() >= 16
        && text.is_ascii()
    {
        return single_ascii_match(text.as_bytes(), *byte);
    }
    let fits = text.len() <= ascii.len();
    if fits && text.is_ascii() {
        if !needle.is_ascii() {
            return false;
        }
        let buf = &mut ascii[..text.len()];
        buf.copy_from_slice(text.as_bytes());
        buf.make_ascii_lowercase();
        if buf.len() >= 16 {
            // Long ASCII names can use the standard substring search
            // instead of comparing a complete window at every byte.
            return long_ascii_contains(buf, needle);
        }
        let needle = needle.as_bytes();
        if needle.is_empty() {
            return true;
        }
        buf.windows(needle.len())
            .any(|candidate| candidate == needle)
    } else if !fits && !needle.is_ascii() && text.is_ascii() {
        // Lowercasing an ASCII label cannot produce the Unicode needle.
        false
    } else {
        text.to_lowercase().contains(needle)
    }
}

// A one-byte query only needs the possible original bytes. Keep this
// separate from the Unicode case map: e.g. non-ASCII K can become ASCII k.
#[inline(never)]
fn single_ascii_match(text: &[u8], folded: u8) -> bool {
    if folded.is_ascii_lowercase() {
        memchr::memchr2(folded, folded.to_ascii_uppercase(), text).is_some()
    } else if folded.is_ascii_uppercase() {
        false
    } else {
        memchr::memchr(folded, text).is_some()
    }
}

#[inline(never)]
fn long_ascii_contains(buf: &[u8], needle: &str) -> bool {
    // The caller copied an ASCII label into the scratch buffer.
    std::str::from_utf8(buf).expect("ASCII search label").contains(needle)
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

// Session and provider search keep literal substring semantics. For models
// preserve that optimized scan for one word, but allow terms to span a model
// name and its group, just like the Desktop picker.
enum ModelFilter<'a> {
    Literal(CatalogFilter<'a>),
    Words {
        terms: Vec<String>,
        ascii: String,
        group: Option<(&'a str, String)>,
    },
}

impl<'a> ModelFilter<'a> {
    fn new(query: &str) -> Self {
        if query.split_whitespace().nth(1).is_none() {
            return Self::Literal(CatalogFilter::new(query));
        }
        Self::Words {
            terms: query.split_whitespace().map(str::to_lowercase).collect(),
            ascii: String::new(),
            group: None,
        }
    }

    fn includes(&mut self, name: &str, heading: Option<&'a str>) -> bool {
        match self {
            Self::Literal(filter) => filter.includes(name, heading),
            Self::Words { terms, ascii, group } => {
                crate::primitives::model::matches_terms(terms, name, heading, ascii, group)
            }
        }
    }
}

pub(crate) fn model_group(option: &wire::SettingChoice) -> Option<&str> {
    option.group.as_deref().filter(|group| !group.trim().is_empty())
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
                let mut filter = ModelFilter::new(query);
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
        let mut filter = (!scan.is_empty()).then(|| ModelFilter::new(query));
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
    const MAX_CHOICES: usize = 4_096;

    #[inline(never)]
    fn unfiltered_rows(options: &[wire::SettingChoice]) -> std::rc::Rc<[ModelLine]> {
        let group = model_group(&options[0]);
        let run = options[1..].iter().position(|option| model_group(option) != group)
            .map_or(options.len(), |i| i + 1);
        let header = usize::from(group.is_some());
        if run == options.len() {
            // Build an exactly sized shared slice without a second array.
            return (0..run + header).map(|row| {
                if row < header {
                    ModelLine::Provider(0)
                } else {
                    ModelLine::Choice((row - header) as u16)
                }
            }).collect();
        }

        // Keep the old builder for mixed providers. Its already verified
        // leading group needs no second string comparison.
        let capacity = (run + header).max(4).next_power_of_two();
        let mut result = Vec::with_capacity(capacity);
        if group.is_some() {
            result.push(ModelLine::Provider(0));
        }
        result.extend((0..run).map(|i| ModelLine::Choice(i as u16)));
        let mut group = group;
        for (index, option) in options[run..].iter().enumerate() {
            let index = (run + index) as u16;
            let provider = model_group(option);
            if group != provider {
                group = provider;
                if provider.is_some() {
                    result.push(ModelLine::Provider(index));
                }
            }
            result.push(ModelLine::Choice(index));
        }
        result.into()
    }

    pub(crate) fn rows(
        &mut self,
        view: (u64, u64),
        query: &str,
        options: &[wire::SettingChoice],
    ) -> Option<(std::rc::Rc<[ModelLine]>, bool)> {
        let query = query.trim();
        // Keep the old path for small catalogs or a query/catalog outside
        // the compact plan budget. No persistent cache of arbitrary input.
        if !(Self::EAGER_ROWS + 1..=Self::MAX_CHOICES).contains(&options.len()) || query.len() > 256 {
            *self = Self::default();
            return None;
        }
        if let Some(plan) = self.cached.as_ref()
            && plan.view == view
            && plan.query == query
        {
            return Some((plan.rows.clone(), false));
        }
        if query.is_empty() && options.len() >= 256 {
            let rows = Self::unfiltered_rows(options);
            self.cached = Some(PreparedModelRows {
                view, query: String::new(), rows: rows.clone(),
            });
            return Some((rows, true));
        }
        let mut result = Vec::new();
        let mut group = None;
        let mut filter = ModelFilter::new(query);
        for (index, option) in options.iter().enumerate() {
            let provider = model_group(option);
            if !filter.includes(&option.name, provider) {
                continue;
            }
            let index = index as u16; // window bounded by MAX_CHOICES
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
    fn word_search_matches_across_label_and_heading_in_both_lists() {
        let values: Vec<_> = (0..64).map(|i| choice(i, Some(if i % 2 == 0 { "API" } else { "Облако" }))).collect();
        let mut plan = ModelProjection::default();
        let mut search = ModelSearch::default();
        for q in ["  API  НОМЕР  42 ", "42 api", "модель 42 API"] {
            let (rows, _) = plan.rows((1, 1), q, &values).unwrap();
            assert_eq!(&*rows, &[ModelLine::Provider(42), ModelLine::Choice(42)]);
            assert_eq!(search.matching((1, 1), q, &values).collect::<Vec<_>>(), [42]);
        }
    }

    #[test]
    fn unfiltered_plan_keeps_provider_reentry_and_original_choice_positions() {
        for n in [255, 256, 257, 1024, 4096] {
            let values: Vec<_> = (0..n).map(|i| choice(i, match i {
                0..=63 | 129..=199 => Some("Повторяющаяся группа"),
                65 | 127 | 128 | 255 | 256 => Some("Другой провайдер"),
                _ => None,
            })).collect();
            let mut expected = Vec::new();
            let mut group = None;
            for (i, option) in values.iter().enumerate() {
                let provider = option.group.as_deref();
                if group != provider {
                    group = provider;
                    if provider.is_some() {
                        expected.push(ModelLine::Provider(i as u16));
                    }
                }
                expected.push(ModelLine::Choice(i as u16));
            }
            let mut plan = ModelProjection::default();
            let (result, changed) = plan.rows((3, 7), "  ", &values).unwrap();
            assert!(changed);
            assert_eq!(result.as_ref(), &expected);
            let (same, changed) = plan.rows((3, 7), "", &values).unwrap();
            assert!(!changed && Rc::ptr_eq(&result, &same));
            let (next, changed) = plan.rows((3, 8), "", &values).unwrap();
            assert!(changed && !Rc::ptr_eq(&result, &next));
            assert_eq!(next.as_ref(), &expected);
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
    fn ascii_fold_preserves_short_last_byte_and_repeated_candidates() {
        let mut buffer = [0; 128];
        let labels = [
            "A", "aaAAAAAAaB", "OpenCode GPT", "EN CODE GPT xyz", "AéΣ mixed model",
            "the repeated ascii label near the end Ai",
        ];
        for label in labels {
            for query in ["", "a", "ab", "xyz", "ai", "GPT", "éσ", "name too long for this label"] {
                assert_eq!(
                    super::folded_contains(label, query, &mut buffer),
                    label.to_lowercase().contains(query),
                );
            }
        }
    }

    #[test]
    fn one_character_picker_query_keeps_unicode_folding_and_ascii_literals() {
        for name in [
            "some-lowercase-ALPHA",
            "A textual Kelvin casing example",
            "İstanbul and a Unicode dotted I",
            ".path with literal separators",
            &"a long ASCII name with a distant Z".repeat(20),
        ] {
            for query in ["k", "i", "z", "a", ".", " ", "K", "K"] {
                let mut filter = CatalogFilter::new(query);
                assert_eq!(
                    filter.includes(name, None),
                    name.to_lowercase().contains(&query.trim().to_lowercase()),
                    "{query:?} in {name:?}"
                );
            }
        }
    }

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
    // Runs are maximal, so each later run of this project is separated
    // from the previous one by at least one row in another group.
    fn append_separated(&mut self, next: std::ops::Range<usize>) {
        match self {
            Self::Contiguous(range) => {
                // Match the same geometric capacity as appending each index.
                let capacity = (range.len() + next.len()).max(4).next_power_of_two();
                let mut indices = Vec::with_capacity(capacity);
                indices.extend(range.clone());
                indices.extend(next);
                *self = Self::Scattered(indices);
            }
            Self::Scattered(indices) if next.len() == 1 => indices.push(next.start),
            Self::Scattered(indices) => {
                let required = indices.len() + next.len();
                if required > indices.capacity() {
                    indices.reserve_exact(required.max(4).next_power_of_two() - indices.len());
                }
                indices.extend(next);
            }
        }
    }

    // Random access for virtualized drawer rows must not walk the mapped range.
    pub(crate) fn index(&self, offset: usize) -> Option<usize> {
        match self {
            Self::Contiguous(range) => (offset < range.len()).then(|| range.start + offset),
            Self::Scattered(indices) => indices.get(offset).copied(),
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
    let project = first.project();
    let end = chats.iter().take_while(|chat| chat.project() == project).count();
    let groups = vec![SessionGroup::Contiguous(0..end)];
    if end == chats.len() {
        return groups;
    }

    append_project_runs(chats, end, project, groups)
}

#[inline(never)]
fn append_project_runs(
    chats: &[impl SessionRow],
    mut start: usize,
    first_project: uuid::Uuid,
    mut groups: Vec<SessionGroup>,
) -> Vec<SessionGroup> {
    let mut positions = HashMap::from([(first_project, 0)]);
    // Keep adjacent project rows as whole ranges, even after the first
    // group. Each run needs one lookup and one append, not one per row.
    while let Some(chat) = chats.get(start) {
        let project = chat.project();
        let end = start + 1
            + chats[start + 1..].iter().take_while(|chat| chat.project() == project).count();
        let range = start..end;
        match positions.entry(project) {
            Entry::Occupied(at) => groups[*at.get()].append_separated(range),
            Entry::Vacant(at) => {
                at.insert(groups.len());
                groups.push(SessionGroup::Contiguous(range));
            }
        }
        start = end;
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
            self.update_matches(chats, groups, query);
        }
        SessionFilter::Cached(&self.hits)
    }

    #[inline(never)]
    fn update_matches(
        &mut self,
        chats: &[impl SessionRow],
        groups: &[SessionGroup],
        query: &str,
    ) {
        // Use the same normalized query for a refinement or a full scan.
        let mut search = CatalogFilter::new(query);
        let narrowed = self.count == chats.len() && !self.query.is_empty()
            && query.starts_with(&self.query)
            && self.narrow_matches(chats, groups, &mut search);

        self.query.clear();
        self.query.reserve_exact(query.len());
        self.query.push_str(query);
        if narrowed {
            return;
        }
        self.count = chats.len();
        let words = chats.len().div_ceil(64);
        self.hits.clear();
        self.hits.reserve_exact(words);
        self.hits.resize(words, 0);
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

    #[inline(never)]
    fn narrow_matches<'data>(
        &mut self,
        chats: &'data [impl SessionRow],
        groups: &[SessionGroup],
        search: &mut CatalogFilter<'data>,
    ) -> bool {
        let candidates = self.hits.iter().map(|word| word.count_ones() as usize).sum::<usize>();
        if candidates > chats.len() / 4 {
            return false;
        }
        // A raw prefix is not always a lowercase prefix: adding a Greek
        // letter can change the previous word-final sigma. Narrow only
        // when the exact matcher can prove that no old miss can reappear.
        let prefix = if self.query.is_ascii() {
            search.needle.as_bytes().get(..self.query.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(self.query.as_bytes()))
        } else {
            search.needle.starts_with(&self.query.to_lowercase())
        };
        if !prefix {
            return false;
        }

        if candidates != 0 {
            if chats.len() >= 256 && candidates <= chats.len() / 16 {
                if self.narrow_contiguous_matches(chats, groups, search) {
                    return true;
                }
                // A rare scattered query also has independent match bits.
                // With all its workspaces in the existing memo, visiting
                // them in source order cannot add any workspace folds.
                if candidates <= search.cached_groups.len() {
                    self.narrow_hit_words(chats, search);
                    return true;
                }
            } else if chats.len() >= 1024 && groups.len() <= 8 {
                // Medium-density refinements still have mostly zero bits.
                // Walk them in drawer order only after proving the runs are
                // consecutive and cover the whole catalog.
                let covered = groups.iter().try_fold(0, |end, group| match group {
                    SessionGroup::Contiguous(range) if range.start == end && range.end >= end => {
                        Some(range.end)
                    }
                    _ => None,
                });
                if covered == Some(chats.len()) {
                    self.narrow_hit_words(chats, search);
                    return true;
                }
            }
            // Reuse the previous bitmap rather than retaining another
            // query or an index. Keep the drawer's project order when
            // checking the surviving titles and workspace labels.
            for index in groups.iter().flat_map(SessionGroup::indexes) {
                let word = &mut self.hits[index / 64];
                let bit = 1_u64 << (index % 64);
                if *word & bit == 0 {
                    continue;
                }
                let (title, workspace) = chats[index].labels();
                if !search.includes(title, Some(workspace)) {
                    *word &= !bit;
                }
            }
        }
        true
    }

    // Only contiguous groups retain source order. Leave the ordinary
    // grouped traversal intact when any positions were gathered out of order.
    #[cold]
    #[inline(never)]
    fn narrow_contiguous_matches<'data>(
        &mut self,
        chats: &'data [impl SessionRow],
        groups: &[SessionGroup],
        search: &mut CatalogFilter<'data>,
    ) -> bool {
        if groups.len() > 32
            || groups.iter().any(|group| matches!(group, SessionGroup::Scattered(_)))
        {
            return false;
        }
        self.narrow_hit_words(chats, search);
        true
    }

    #[inline]
    fn narrow_hit_words<'data>(
        &mut self,
        chats: &'data [impl SessionRow],
        search: &mut CatalogFilter<'data>,
    ) {
        for (index, word) in self.hits.iter_mut().enumerate() {
            let mut remaining = *word;
            while remaining != 0 {
                let bit = remaining.trailing_zeros();
                remaining &= remaining - 1;
                let (title, workspace) = chats[index * 64 + bit as usize].labels();
                if !search.includes(title, Some(workspace)) {
                    *word &= !(1_u64 << bit);
                }
            }
        }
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
    fn project_runs_keep_group_order_and_source_positions() {
        let runs = [(42, 4), (2, 9), (42, 29), (13, 8), (2, 1), (42, 31)];
        let mut chats = Vec::new();
        for (project, len) in runs {
            for _ in 0..len {
                chats.push(wire::Chat {
                    id: format!("session-{}", chats.len()),
                    title: "Identical displayed title".into(),
                    workspace: "Identical workspace".into(),
                    project: uuid::Uuid::from_u128(project),
                    archived: false, running: false,
                    pending: 0,
                    updated_at_ms: 0,
                });
            }
        }
        let groups = session_groups(&chats);
        let a = (0..4).chain(13..42).chain(51..82).collect::<Vec<_>>();
        let b = (4..13).chain(50..51).collect::<Vec<_>>();
        assert_eq!(
            groups.iter().map(|g| g.indexes().collect::<Vec<_>>()).collect::<Vec<_>>(),
            [a, b, (42..50).collect()],
        );
        assert!(matches!(groups[2], SessionGroup::Contiguous(_)));
    }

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
                archived: false, running: false,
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

    #[test]
    fn session_group_random_access_matches_iterator() {
        for group in [
            SessionGroup::Contiguous(0..0),
            SessionGroup::Contiguous(9..1),
            SessionGroup::Contiguous(12..31),
            SessionGroup::Contiguous(usize::MAX - 12..usize::MAX),
            SessionGroup::Scattered(vec![]),
            SessionGroup::Scattered(vec![4]),
            SessionGroup::Scattered(vec![0, 2, 3, 17, usize::MAX]),
        ] {
            for offset in (0..32).chain([usize::MAX - 1, usize::MAX]) {
                assert_eq!(group.index(offset), group.indexes().nth(offset));
            }
        }
    }

    fn card(index: usize) -> wire::Chat {
        wire::Chat {
            id: format!("original-{index}"),
            title: if index % 4 == 0 { "Проверка".into() } else { format!("Сессия {index}") },
            workspace: if index % 9 == 0 { "Узел проверки".into() } else { "Одинаковый проект".into() },
            project: uuid::Uuid::from_u128((index % 17 + 1) as u128),
            archived: false, running: false,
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
    fn a_narrowed_query_keeps_positions_and_does_not_hide_greek_case_changes() {
        let mut chats: Vec<_> = (0..100).map(|i| wire::Chat {
            id: format!("chat-{i}"),
            title: "Default title".into(),
            workspace: "Default project".into(),
            project: uuid::Uuid::from_u128((i % 4) as u128 + 1),
            archived: false, running: false,
            pending: 0,
            updated_at_ms: 0,
        }).collect();
        chats[49].title = "Zebra performance".into();
        chats[63].title = "Zebra profile".into();
        chats[64].workspace = "Zebra performance notes".into();
        chats[75].title = "AΣ ending".into();
        chats[98].title = "AΣB with another letter".into();
        let groups = session_groups(&chats);
        let mut search = SessionSearch::default();
        let mut queried = |query| {
            let mut filter = search.filter(&chats, &groups, query);
            (0..chats.len()).filter(|&i| filter.includes(i, &chats[i])).collect::<Vec<_>>()
        };

        assert_eq!(queried("Ze"), [49, 63, 64]);
        assert_eq!(queried("Zebra pe"), [49, 64]);
        assert_eq!(queried("Zebra profile"), [63]);
        assert_eq!(queried("AΣ"), [75]);
        // Lowercasing AΣ yields a final sigma; AΣB yields an ordinary
        // sigma. A raw string prefix cannot reuse the old positive bits.
        assert_eq!(queried("AΣB"), [98]);
        assert!(queried("missing").is_empty());
        assert!(queried("missing letter").is_empty());
    }

    #[test]
    fn a_sparse_refinement_preserves_project_order_and_word_edges() {
        let mut chats = (0..513).map(card).collect::<Vec<_>>();
        for (i, chat) in chats.iter_mut().enumerate() {
            chat.project = uuid::Uuid::from_u128((i / 47 + 1) as u128);
        }
        for &at in &[0, 63, 64, 127, 128, 511, 512] {
            chats[at].title = "Zebra paper".into();
        }
        chats[64].title = "Zebra profile".into();
        chats[512].title.clear();
        chats[512].workspace = "Zebra paper project".into();
        let mut search = SessionSearch::default();
        for scattered in [false, true] {
            if scattered {
                let previous_project = chats[7].project;
                chats[500].project = previous_project;
                search.invalidate();
            }
            let groups = session_groups(&chats);
            for q in ["Ze", "Zebra p", "Zebra pa", "Zebra pap", "Zebra paper", "Zebra papers"] {
                let expected = found(&chats, &groups, SessionFilter::Fresh(CatalogFilter::new(q)));
                assert_eq!(found(&chats, &groups, search.filter(&chats, &groups, q)), expected);
            }
            assert_eq!(
                found(&chats, &groups, search.filter(&chats, &groups, "Zebra paper")),
                found(&chats, &groups, SessionFilter::Fresh(CatalogFilter::new("Zebra paper"))),
            );
        }
    }

    #[test]
    fn moderately_sparse_refinement_keeps_word_and_project_boundaries() {
        let mut chats = (0..2049).map(card).collect::<Vec<_>>();
        for (i, chat) in chats.iter_mut().enumerate() {
            chat.project = uuid::Uuid::from_u128((i / 301 + 1) as u128);
            chat.title = match (i % 8, i % 3) {
                (0, 0) => "Zebra paper".into(),
                (0, _) => "Zebra photo".into(),
                _ => "Other session".into(),
            };
        }
        chats[63].workspace = "Zebra paper".into();
        chats[64].workspace = "Zebra photo".into();
        chats[2048].title = "Zebra paper final".into();

        let mut search = SessionSearch::default();
        for scattered in [false, true] {
            if scattered {
                chats[1500].project = chats[0].project;
                search.invalidate();
            }
            let groups = session_groups(&chats);
            for query in ["Zebra", "Zebra p", "Zebra pap", "Zebra paper", "Zebra photo", "Zebra"] {
                let expected = found(&chats, &groups, SessionFilter::Fresh(CatalogFilter::new(query)));
                assert_eq!(found(&chats, &groups, search.filter(&chats, &groups, query)), expected);
            }
        }
    }

    #[test]
    fn scattered_sparse_session_refinement_keeps_group_order_and_exact_choices() {
        let mut chats = (0..4096).map(card).collect::<Vec<_>>();
        for (i, chat) in chats.iter_mut().enumerate() {
            chat.project = uuid::Uuid::from_u128((i % 71 + 1) as u128);
        }
        for (slot, i) in [0, 63, 64, 127, 1025, 2011, 4094, 4095].into_iter().enumerate() {
            chats[i].title = if slot % 2 == 0 { "Zebra paper".into() } else { "Zebra photo".into() };
            chats[i].workspace = format!("Проект проверки {slot}");
        }
        let groups = session_groups(&chats);
        assert!(groups.iter().any(|g| matches!(g, SessionGroup::Scattered(_))));
        let mut search = SessionSearch::default();
        for query in ["Z", "Ze", "Zebra", "Zebra p", "Zebra pa", "Zebra pap", "Zebra photo", "Zebra photos", "Z"] {
            let expected = found(&chats, &groups, SessionFilter::Fresh(CatalogFilter::new(query)));
            assert_eq!(found(&chats, &groups, search.filter(&chats, &groups, query)), expected);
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
