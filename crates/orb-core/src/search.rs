use std::collections::HashMap;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::system::WindowId;

/// Lower-cases and strips diacritics so "cai dat" finds "Cài đặt".
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(|c| match c {
            'đ' | 'Đ' => 'd'.to_lowercase(),
            c => c.to_lowercase(),
        })
        .collect()
}

/// Both arguments must already be folded.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let mut total = None;
    for token in query.split_whitespace() {
        *total.get_or_insert(0) += score_token(token, text)?;
    }
    total
}

fn score_token(token: &str, text: &str) -> Option<i32> {
    if text == token {
        return Some(1000);
    }
    let length = text.len().min(99) as i32;
    if text.starts_with(token) {
        return Some(900 - length);
    }
    let found = text.find(token);
    let at_word = |i: usize| {
        text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric())
    };
    if found.is_some_and(at_word) {
        return Some(700 - length);
    }
    if token.len() > 1 {
        let mut previous = ' ';
        let mut initials = text.chars().filter(|&c| {
            let start = c.is_alphanumeric() && !previous.is_alphanumeric();
            previous = c;
            start
        });
        if token.chars().all(|c| initials.next() == Some(c)) {
            return Some(600 - length);
        }
    }
    if found.is_some() {
        return Some(500 - length);
    }
    if token.len() < 2 {
        return None;
    }
    // Ordered subsequence: reward adjacency, penalise gaps.
    let mut chars = text.chars().enumerate();
    let (mut previous, mut total) = (None::<usize>, 200);
    for wanted in token.chars() {
        let (i, _) = chars.find(|&(_, c)| c == wanted)?;
        if let Some(p) = previous {
            total += if i == p + 1 {
                8
            } else {
                -((i - p).min(10) as i32)
            };
        }
        previous = Some(i);
    }
    Some((total - length / 4).clamp(1, 399))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Window,
    Running,
    Pinned,
    Recent,
    Custom,
    Installed,
    QuickSetting,
    System,
    File,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemCommand {
    Lock,
    Sleep,
    Restart,
    ShutDown,
    SignOut,
    Mute,
    VolumeUp,
    VolumeDown,
    PlayPause,
    NextTrack,
    TaskManager,
    Explorer,
    ShowDesktop,
}

/// What selecting an item does. Data only, so it can be tested.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    App {
        key: String,
        name: String,
        target: String,
    },
    Window(WindowId),
    Open {
        target: String,
        args: String,
    },
    System(SystemCommand),
    Setting(usize),
    /// Starting with Windows; kept in the registry, not in the settings.
    Startup,
    OpenSettings,
    EditSettingsFile,
    RestoreDefaults,
    ToggleOrb,
    Exit,
    /// The speaker level; changed in steps.
    Volume,
    Mute,
    /// A keyboard layout handle.
    Language(usize),
    /// A saved Wi-Fi profile.
    Wifi(String),
    /// A power scheme GUID.
    PowerPlan(u128),
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Items sharing a key are the same thing; only the best ranked one is shown.
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub kind: ItemKind,
    pub action: Action,
    /// Segoe Fluent Icons code point, used when there is no shell icon.
    pub glyph: Option<char>,
    /// Shell parsing name or path to load an icon from.
    pub icon: Option<String>,
    pub running: bool,
    pub active: bool,
    pub windows: usize,
    pub confirm: bool,
    folded_title: String,
    folded_keywords: String,
}

impl Item {
    pub fn new(
        key: impl Into<String>,
        title: impl Into<String>,
        kind: ItemKind,
        action: Action,
    ) -> Self {
        let title = title.into();
        Self {
            folded_title: fold(&title),
            key: key.into(),
            title,
            kind,
            action,
            subtitle: String::new(),
            glyph: None,
            icon: None,
            running: false,
            active: false,
            windows: 0,
            confirm: false,
            folded_keywords: String::new(),
        }
    }

    pub fn subtitle(mut self, text: impl Into<String>) -> Self {
        self.subtitle = text.into();
        self
    }

    pub fn keywords(mut self, text: &str) -> Self {
        self.folded_keywords = fold(text);
        self
    }

    pub fn glyph(mut self, glyph: char) -> Self {
        self.glyph = Some(glyph);
        self
    }

    pub fn icon(mut self, source: impl Into<String>) -> Self {
        self.icon = Some(source.into());
        self
    }

    fn rank(&self, query: &str) -> Option<i32> {
        let title = score(query, &self.folded_title);
        let keyword = if self.folded_keywords.is_empty() {
            None
        } else {
            score(query, &self.folded_keywords).map(|s| s - 100)
        };
        let bonus = match self.kind {
            ItemKind::Running => 60,
            ItemKind::Window => 50,
            ItemKind::Pinned => 45,
            ItemKind::Recent => 40,
            ItemKind::Custom => 35,
            ItemKind::Installed => 30,
            ItemKind::QuickSetting => 20,
            ItemKind::System => 15,
            ItemKind::File => 0,
        };
        title.max(keyword).map(|s| s + bonus)
    }
}

/// Ranks cached items. Never touches the disk or the window list.
pub fn search<'a>(query: &str, items: impl Iterator<Item = &'a Item>, max: usize) -> Vec<&'a Item> {
    let query = fold(query.trim());
    let mut best: HashMap<&str, (&Item, i32)> = HashMap::new();
    for item in items {
        let Some(score) = item.rank(&query) else {
            continue;
        };
        let entry = best.entry(&item.key).or_insert((item, score));
        if score > entry.1 {
            *entry = (item, score);
        }
    }
    // A built-in command that duplicates an app (e.g. Task Manager) is listed once.
    let apps: Vec<&str> = best
        .values()
        .filter(|(i, _)| {
            matches!(
                i.kind,
                ItemKind::Installed | ItemKind::Running | ItemKind::Pinned
            )
        })
        .map(|(i, _)| i.folded_title.as_str())
        .collect();
    let mut ranked: Vec<(&Item, i32)> = best
        .values()
        .copied()
        .filter(|(i, _)| i.kind != ItemKind::System || !apps.contains(&i.folded_title.as_str()))
        .collect();
    ranked.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.0.folded_title.cmp(&b.0.folded_title))
    });
    ranked.into_iter().take(max).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(query: &str, text: &str) -> Option<i32> {
        score(&fold(query), &fold(text))
    }

    #[test]
    fn fuzzy_matches() {
        for (query, text) in [
            ("vsc", "Visual Studio Code"),
            ("stu code", "Visual Studio Code"),
            ("ntpd", "Notepad"),
            ("cai dat", "Cài đặt"),
        ] {
            assert!(s(query, text).is_some(), "{query} -> {text}");
        }
        assert!(s("xyz", "Notepad").is_none());
        assert!(s("note", "Notepad") > s("note", "Network Tools Extra"));
    }

    #[test]
    fn running_copy_wins_over_installed_and_appears_once() {
        let items = [
            Item::new("app:n", "Notepad", ItemKind::Installed, Action::Exit),
            Item::new("app:n", "Notepad", ItemKind::Running, Action::Exit),
        ];
        let found = search("note", items.iter(), 10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, ItemKind::Running);
    }
}
