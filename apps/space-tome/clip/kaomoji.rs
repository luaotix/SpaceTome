//! Built-in faces stay in the executable. Only names, additions and hidden
//! preset values travel with the user's clipboard preferences.
use super::{
    catalog::{Item, Tab},
    native::Output,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::Arc};

const READ: &str = "颜文字设置有误，已保留原件，暂时只能使用内置内容";
const MAX_GROUPS: usize = 64;
const MAX_ADDED: usize = 2048;

pub mod prefs {
    use super::*;
    pub fn serialize<S: serde::Serializer>(
        v: &Option<Arc<Value>>,
        s: S,
    ) -> Result<S::Ok, S::Error> {
        v.as_deref().serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> Result<Option<Arc<Value>>, D::Error> {
        Ok(Option::<Value>::deserialize(d)?.map(Arc::new))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Manage {
    New,
    Rename,
    Remove,
    Add,
    Delete,
    Restore,
}
impl Manage {
    pub fn label(self) -> &'static str {
        match self {
            Self::New => "新建分组",
            Self::Rename => "重命名分组",
            Self::Remove => "删除空分组",
            Self::Add => "添加颜文字",
            Self::Delete => "删除颜文字",
            Self::Restore => "恢复内置颜文字",
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(deny_unknown_fields)]
struct Group {
    name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    added: Vec<String>,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Book {
    // Preset group numbering is part of the TSV format. Only empty,
    // user-created groups after these fixed slots can be removed.
    groups: Vec<Group>,
    hidden: Vec<String>,
}
fn presets() -> &'static [&'static str] {
    Tab::Kaomoji.categories()
}
impl Default for Book {
    fn default() -> Self {
        Self {
            groups: presets()
                .iter()
                .map(|name| Group {
                    name: name.to_string(),
                    ..Default::default()
                })
                .collect(),
            hidden: vec![],
        }
    }
}
fn single(s: &str, limit: usize) -> bool {
    !s.is_empty() && s.trim() == s && !s.contains(char::is_control) && s.chars().count() <= limit
}
pub fn valid(face: &str) -> bool {
    single(face, 64)
}
impl Book {
    pub fn read(value: Option<&Value>) -> Output<Self> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        let book = Self::deserialize(value).map_err(|_| READ)?;
        book.check().map_err(|_| READ)?;
        Ok(book)
    }
    pub fn encoded(&self) -> Output<Arc<Value>> {
        serde_json::to_value(self)
            .map(Arc::new)
            .map_err(|_| "无法保存颜文字")
    }
    pub fn count(&self) -> usize {
        self.groups.len()
    }
    pub fn name(&self, index: usize) -> &str {
        &self.groups[index].name
    }
    pub fn removable(&self, index: usize) -> bool {
        index >= presets().len() && self.groups.get(index).is_some_and(|g| g.added.is_empty())
    }
    pub fn restorable(&self) -> bool {
        self.hidden
            .iter()
            .any(|v| !self.groups.iter().any(|g| g.added.contains(v)))
    }
    pub fn items(&self) -> Vec<Item> {
        let mut items = vec![];
        for (i, g) in self.groups.iter().enumerate() {
            items.extend(g.added.iter().map(|s| Item::custom(i, &g.name, s)));
        }
        let hidden: HashSet<_> = self.hidden.iter().map(String::as_str).collect();
        for item in Tab::Kaomoji.items() {
            if !hidden.contains(item.glyphs[0].as_ref()) {
                items.push(item.in_group(self.name(item.category)));
            }
        }
        items
    }
    fn check(&self) -> Output<()> {
        if self.groups.len() < presets().len() || self.groups.len() > MAX_GROUPS {
            return Err("最多可创建 64 个分组");
        }
        if self.groups.iter().map(|g| g.added.len()).sum::<usize>() > MAX_ADDED {
            return Err("自定义颜文字已达 2,048 个");
        }
        let mut seen: HashSet<&str> = Tab::Kaomoji
            .items()
            .iter()
            .map(|i| i.glyphs[0].as_ref())
            .collect();
        for v in &self.hidden {
            if !seen.remove(v.as_str()) {
                return Err(READ);
            }
        }
        let mut names = HashSet::from(["最近使用".to_owned()]);
        for g in &self.groups {
            if !single(&g.name, 24) {
                return Err("请输入 1 到 24 个字符的分组名");
            }
            if !names.insert(g.name.to_lowercase()) {
                return Err("分组名已存在");
            }
            for v in &g.added {
                if !valid(v) {
                    return Err("请输入一行颜文字，最多 64 个字符");
                }
                if !seen.insert(v) {
                    return Err("这个颜文字已存在，可直接搜索使用");
                }
            }
        }
        Ok(())
    }
    // Edit a copy, so invalid input or a failed settings write leaves the
    // current selection and original library intact.
    pub fn edited(&self, op: Manage, index: usize, input: &str) -> Output<(Self, usize)> {
        let mut next = self.clone();
        let group = next.groups.get_mut(index).ok_or("请先选择分组")?;
        let mut target = index;
        match op {
            Manage::New => {
                target = next.groups.len();
                next.groups.push(Group {
                    name: input.to_owned(),
                    ..Default::default()
                });
            }
            Manage::Rename => group.name = input.to_owned(),
            Manage::Remove => {
                if !self.removable(index) {
                    return Err("仅能删除自建的空分组");
                }
                next.groups.remove(index);
                target = index.min(next.groups.len() - 1);
            }
            Manage::Add => group.added.insert(0, input.to_owned()),
            Manage::Delete => {
                if let Some(i) = group.added.iter().position(|v| v == input) {
                    group.added.remove(i);
                } else if Tab::Kaomoji
                    .items()
                    .iter()
                    .any(|i| i.category == index && i.glyphs[0] == input)
                {
                    next.hidden.push(input.to_owned());
                } else {
                    return Err("请先选择颜文字");
                }
            }
            Manage::Restore => {
                next.hidden
                    .retain(|v| next.groups.iter().any(|g| g.added.contains(v)));
            }
        }
        next.check()?;
        Ok((next, target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn user_faces_roundtrip_and_restoring_never_overwrites_additions() {
        let book = Book::default();
        let (book, i) = book.edited(Manage::New, 0, "我的分组").unwrap();
        let (book, _) = book.edited(Manage::Add, i, "( ˘ω˘ )っ♡").unwrap();
        assert!(book.edited(Manage::Remove, i, "").is_err());
        assert!(book.edited(Manage::Add, i, "( ˘ω˘ )っ♡").is_err());
        let (book, _) = book.edited(Manage::Rename, i, "日常问候").unwrap();
        let (book, _) = book.edited(Manage::Delete, 0, "(^_^)").unwrap();
        assert!(book.restorable());
        let saved = Book::read(Some(&book.encoded().unwrap())).unwrap();
        assert_eq!(saved.name(i), "日常问候");
        assert!(!saved.items().iter().any(|i| i.glyphs[0] == "(^_^)"));
        let (saved, _) = saved.edited(Manage::Restore, 0, "").unwrap();
        assert_eq!(saved.items().len(), Tab::Kaomoji.items().len() + 1);
        let (saved, _) = saved.edited(Manage::Delete, i, "( ˘ω˘ )っ♡").unwrap();
        assert!(saved.edited(Manage::Remove, i, "").is_ok());
        assert!(saved.edited(Manage::Remove, 0, "").is_err());
    }
    #[test]
    fn reject_invalid_or_ambiguous_input() {
        let book = Book::default();
        for name in ["", "最近使用", "开心", "\t", "换\n行"] {
            assert!(book.edited(Manage::New, 0, name).is_err());
        }
        assert!(book.edited(Manage::Add, 0, &"😃".repeat(65)).is_err());
        assert!(Book::read(Some(&serde_json::json!({"groups":[],"hidden":[]}))).is_err());
    }
}
