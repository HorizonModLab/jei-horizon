//! Compile once per edit. Tooltip and tag extraction is deferred until requested.
use super::*;
use mod_api::{ItemResource, TooltipElement};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Query(Vec<Vec<(bool, String)>>);
impl Query {
    pub fn parse(raw: &str) -> Self {
        let mut groups = Vec::new();
        let mut all = Vec::new();
        let mut word = String::new();
        let mut quoted = false;
        for c in raw.trim().to_lowercase().chars().chain(['\0']) {
            if c == '"' {
                quoted = !quoted;
                continue;
            }
            if c == '\0' || (!quoted && (c.is_whitespace() || c == '|')) {
                let neg = word.starts_with('-') && word.len() > 1;
                if neg {
                    word.remove(0);
                }
                if !word.is_empty() {
                    all.push((neg, std::mem::take(&mut word)));
                }
                if (c == '|' || c == '\0') && !all.is_empty() {
                    // Reject by name/namespace before requesting tags and tooltips.
                    all.sort_by_key(|(_, s)| s.starts_with(['#', '$']));
                    groups.push(std::mem::take(&mut all));
                }
            } else {
                word.push(c);
            }
        }
        Self(groups)
    }
    fn matches(
        &self,
        id: &str,
        name: &str,
        fav: bool,
        mut extra: impl FnMut(char, &str) -> bool,
    ) -> bool {
        self.0.is_empty()
            || self.0.iter().any(|and| {
                and.iter().all(|(neg, s)| {
                    let yes = if let Some(v) = s.strip_prefix('@') {
                        id.split_once(':').is_some_and(|(m, _)| m.contains(v))
                    } else if let Some(v) = s.strip_prefix('$') {
                        v.is_empty() || extra('$', v)
                    } else if let Some(v) = s.strip_prefix('#') {
                        v.is_empty() || extra('#', v)
                    } else if s == "*" {
                        fav
                    } else {
                        name.contains(s) || id.contains(s)
                    };
                    yes != *neg
                })
            })
    }
}
pub struct Entry {
    pub key: ItemKey,
    pub id: String,
    name: String,
    tags: Option<String>,
    tip: Option<String>,
}
impl Entry {
    pub fn append(h: &dyn ClientHost, keys: &[ItemKey], list: &mut Vec<Self>) {
        for &key in keys {
            let id = key.id(h);
            if id.is_empty() || id == "minecraft:air" {
                continue;
            }
            let name = h.hover_name(&ItemStack::of(key)).to_lowercase();
            list.push(Self {
                key,
                id,
                name,
                tags: None,
                tip: None,
            });
        }
    }
    pub fn sort(list: &mut [Self]) {
        list.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    }
    pub fn matches(&mut self, h: &dyn ClientHost, q: &Query, fav: bool) -> bool {
        q.matches(&self.id, &self.name, fav, |kind, v| {
            let text = if kind == '$' {
                self.tags.get_or_insert_with(|| {
                    let tags = h.tags();
                    tags.item_tags(self.key)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|t| tags.name(t))
                        .map(|k| k.to_string())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
            } else {
                self.tip.get_or_insert_with(|| {
                    ItemResource::of(&ItemStack::of(self.key))
                        .tooltip(h, false, false)
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|line| match line {
                            TooltipElement::Text { 0: t, .. } => h.text_string(&t).ok(),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                        .to_lowercase()
                })
            };
            text.contains(v)
        })
    }
}
#[derive(Default)]
pub struct Pins {
    pub saved: BTreeSet<String>,
    read_only: bool,
}
impl Pins {
    fn path() -> mod_api::ConfigPath {
        mod_api::ConfigPath::new("favorites.txt").expect("static path")
    }
    pub fn load(h: &dyn ClientHost) -> Self {
        match h.data_files().read(&Self::path()) {
            Ok(data) => {
                if let Ok(s) = String::from_utf8(data) {
                    let saved = s
                        .lines()
                        .filter(|s| !s.is_empty())
                        .map(String::from)
                        .collect::<BTreeSet<_>>();
                    if saved.iter().all(|s| mod_api::Identifier::parse(s).is_ok()) {
                        return Self {
                            saved,
                            read_only: false,
                        };
                    }
                }
            }
            Err(mod_api::ConfigFileError::NotFound) => return Self::default(),
            _ => (),
        }
        Self {
            saved: BTreeSet::new(),
            read_only: true,
        }
    }
    pub fn flip(&mut self, h: &dyn ClientHost, id: &str) -> &'static str {
        let on = self.saved.insert(id.to_owned());
        if !on {
            self.saved.remove(id);
        }
        let data = self
            .saved
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if self.read_only
            || h.data_files()
                .write(&Self::path(), data.as_bytes())
                .is_err()
        {
            return "Закладки изменены только до выхода из мира";
        }
        if on {
            "Добавлено в избранное"
        } else {
            "Убрано из избранного"
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn found(q: &str) -> bool {
        Query::parse(q).matches(
            "twilight_horizon:knight_boots",
            "сапоги ночной стражи",
            true,
            |kind, s| match kind {
                '$' => "c:armor/boots".contains(s),
                _ => "сопротивление".contains(s),
            },
        )
    }
    #[test]
    fn cyrillic_quotes_and_namespace() {
        assert!(found("@Twilight \"САПОГИ ночной\" -меч"));
        assert!(!found("@minecraft сапоги"));
        assert!(!found("\"сапоги стражи\""));
        assert!(found("knight_boots"));
    }
    #[test]
    fn alternatives_negation_and_metadata() {
        assert!(found("кирка|* $boots #сопротивление"));
        assert!(!found("-*|@baggage"));
        assert!(!found("* -$armor"));
        assert!(found(" |  "));
        assert!(!found("кирка |"));
    }
    #[test]
    fn edits_are_literal_and_total() {
        for value in [
            "",
            "-",
            "*",
            "@",
            "#",
            "$",
            "|",
            "🔎",
            "-Я",
            "@foo -\"нет",
            "-|",
            "\"a|b\"",
        ] {
            let _ = found(value);
        }
    }
}

#[test]
fn incomplete_prefixes_and_rejected_names_need_no_metadata() {
    for (q, expected) in [
        ("#", true),
        ("$", true),
        ("#rare @other", false),
        ("$stone dirt", false),
    ] {
        assert_eq!(
            Query::parse(q).matches("lab:rock", "rock", false, |_, _| panic!(
                "unexpected metadata lookup"
            )),
            expected
        );
    }
}
