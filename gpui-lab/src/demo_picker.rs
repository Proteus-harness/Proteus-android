//! Offline sample only. Keep the complete synthetic catalog separate from
//! the choices admitted to the model popup, as on the paired computer.
use crate::wire::*;

fn sample() -> Vec<Setting> {
    serde_json::from_str(include_str!("preview-options.json")).expect("sample settings")
}

pub(super) fn catalog() -> PickerCatalog {
    let fields = sample();
    let mut providers = Vec::<PickerProvider>::new();
    for choice in &fields[0].options {
        let name = choice.group.as_deref().unwrap();
        if providers.last().is_none_or(|p| p.name != name) {
            providers.push(PickerProvider {
                name: name.into(),
                models: vec![],
            });
        }
        let efforts = fields[1]
            .options
            .iter()
            .map(|e| PickerEffort {
                name: e.name.clone(),
                visible: true,
            })
            .collect();
        providers.last_mut().unwrap().models.push(PickerModel {
            id: choice.name.clone(),
            visible: true,
            efforts,
        });
    }
    PickerCatalog {
        revision: "demo-0".into(),
        providers,
    }
}

pub(super) fn apply(catalog: &mut PickerCatalog, edit: PickerEdit) -> bool {
    if edit.revision != catalog.revision {
        return false;
    }
    let Some(group) = catalog.providers.get_mut(edit.provider) else {
        return false;
    };
    let Some(model) = group.models.get_mut(edit.model) else {
        return false;
    };
    match edit.change {
        PickerChange::Visible { visible } => model.visible = visible,
        PickerChange::Effort { index, visible } => {
            let Some(level) = model.efforts.get_mut(index) else {
                return false;
            };
            level.visible = visible;
        }
        PickerChange::Move { to } => {
            if to >= group.models.len() {
                return false;
            }
            let model = group.models.remove(edit.model);
            group.models.insert(to, model);
        }
    }
    let serial = catalog
        .revision
        .strip_prefix("demo-")
        .unwrap()
        .parse::<u64>()
        .unwrap();
    catalog.revision = format!("demo-{}", serial + 1);
    true
}

pub(super) fn options(catalog: &PickerCatalog, current: &[Setting]) -> (Vec<Setting>, bool) {
    let mut fields = sample();
    for f in &mut fields {
        if let Some(old) = current.iter().find(|old| old.id == f.id) {
            f.value.clone_from(&old.value);
        }
    }
    let choices = std::mem::take(&mut fields[0].options);
    let mut blocked = false;
    for provider in &catalog.providers {
        for model in &provider.models {
            let Some(choice) = choices
                .iter()
                .find(|c| c.group.as_ref() == Some(&provider.name) && c.name == model.id)
            else {
                continue;
            };
            if fields[0].value == choice.value {
                blocked = !model.visible;
                fields[1].options.retain(|e| {
                    model.visible
                        && model
                            .efforts
                            .iter()
                            .any(|level| level.visible && level.name == e.name)
                });
            }
            if model.visible {
                fields[0].options.push(choice.clone());
            }
        }
    }
    (fields, blocked)
}

#[test]
fn edits_are_scoped_and_preserve_selection_when_reordering() {
    let mut catalog = catalog();
    let edit = |c: &PickerCatalog, change| PickerEdit {
        revision: c.revision.clone(),
        provider: 0,
        model: 0,
        change,
    };
    let hide = edit(&catalog, PickerChange::Visible { visible: false });
    assert!(apply(&mut catalog, hide.clone()));
    assert!(!apply(&mut catalog, hide));
    let (rows, blocked) = options(&catalog, &[]);
    assert!(blocked && rows[1].options.is_empty());
    assert_eq!(
        rows[0]
            .options
            .iter()
            .map(|m| m.value.as_str())
            .collect::<Vec<_>>(),
        ["b", "c", "d"]
    );
    for change in [
        PickerChange::Visible { visible: true },
        PickerChange::Effort {
            index: 1,
            visible: false,
        },
        PickerChange::Move { to: 2 },
    ] {
        let change = edit(&catalog, change);
        assert!(apply(&mut catalog, change));
    }
    let (rows, blocked) = options(&catalog, &rows);
    assert!(!blocked);
    assert_eq!(rows[0].options[2].value, "a");
    assert_eq!(rows[0].value, "a");
    assert_eq!(rows[1].options.len(), 3);
}
