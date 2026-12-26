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

// The first appearance of a project determines its header and group order.
pub(crate) fn session_groups(chats: &[wire::Chat]) -> Vec<Vec<usize>> {
    let mut positions = HashMap::new();
    let mut groups: Vec<Vec<_>> = Vec::new();
    for (index, chat) in chats.iter().enumerate() {
        let group = *positions.entry(chat.project).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[group].push(index);
    }
    groups
}

#[cfg(test)]
mod session_group_tests {
    use super::session_groups;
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
        assert_eq!(session_groups(&chats), [vec![0, 2], vec![1, 4], vec![3]]);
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
