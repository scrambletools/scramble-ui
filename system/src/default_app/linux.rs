use std::io::ErrorKind;
use std::path::PathBuf;

use super::{Done, Failure, Opener, Share};
use crate::folders::user_home;

const SECTION: &str = "[Default Applications]";

pub async fn ask(opener: &Opener) -> Result<Done, Failure> {
    let entry = entry(opener);
    // A Flatpak can't look where its own entry is.
    if !in_flatpak() && !is_installed(&entry) {
        return Err(Failure::NotInstalled);
    }
    let other = |error: std::io::Error| Failure::Other(error.to_string());
    for list in own_lists() {
        let text = match std::fs::read_to_string(&list) {
            Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
            text => text.map_err(other)?,
        };
        let changed = with_defaults(&text, &opener.mime_types, &entry);
        if changed != text {
            crate::atomic::write_in_folder(&list, changed.as_bytes()).map_err(other)?;
        }
    }
    Ok(Done::Set)
}

pub fn share(opener: &Opener) -> Option<Share> {
    let entry = entry(opener);
    let lists = all_lists()
        .into_iter()
        .filter_map(|list| std::fs::read_to_string(list).ok());
    let lists: Vec<_> = lists.collect();
    let is_ours = |mime: &&&str| {
        let chosen = lists.iter().find_map(|list| default_in(list, mime));
        chosen == Some(&entry)
    };
    Some(Share {
        ours: opener.mime_types.iter().filter(is_ours).count(),
        all: opener.mime_types.len(),
    })
}

pub fn take_over(opener: &Opener, old: &str) -> bool {
    let (old, new) = (format!("{old}.desktop"), entry(opener));
    if is_installed(&old) || (!in_flatpak() && !is_installed(&new)) {
        return false;
    }
    own_lists().into_iter().all(|list| {
        let Ok(text) = std::fs::read_to_string(&list) else {
            return true;
        };
        let changed = renamed(&text, &old, &new);
        changed == text || crate::atomic::write(&list, changed.as_bytes()).is_ok()
    })
}

fn flatpak() -> Option<String> {
    std::env::var("FLATPAK_ID").ok().filter(|id| !id.is_empty())
}

fn in_flatpak() -> bool {
    flatpak().is_some()
}

fn entry(opener: &Opener) -> String {
    let entry = flatpak().unwrap_or_else(|| opener.entry.to_owned());
    format!("{entry}.desktop")
}

fn under_home(folder: &str) -> PathBuf {
    user_home().unwrap_or_else(|| "/".into()).join(folder)
}

fn named(variable: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os(variable)?);
    folder.is_absolute().then_some(folder)
}

fn folders(variable: &str, usual: &str) -> Vec<PathBuf> {
    let named = std::env::var(variable).ok();
    let named = named.filter(|folders| !folders.is_empty());
    let named = named.as_deref().unwrap_or(usual);
    named.split(':').map(PathBuf::from).collect()
}

/// A Flatpak's own `XDG_CONFIG_HOME` is not where the system looks.
fn config_home() -> PathBuf {
    let named = named("XDG_CONFIG_HOME").filter(|_| !in_flatpak());
    named.unwrap_or_else(|| under_home(".config"))
}

fn data_folders() -> Vec<PathBuf> {
    let own = named("XDG_DATA_HOME").unwrap_or_else(|| under_home(".local/share"));
    let mut all = vec![own];
    all.extend(folders("XDG_DATA_DIRS", "/usr/local/share:/usr/share"));
    all
}

fn desktops() -> Vec<String> {
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let desktops = desktops.split(':').filter(|name| !name.is_empty());
    desktops.map(str::to_lowercase).collect()
}

/// The person's list, and a desktop's own one where there is one, as the system reads that first.
fn own_lists() -> Vec<PathBuf> {
    let config = config_home();
    let desktops = desktops().into_iter();
    let desktops = desktops.map(|desktop| config.join(format!("{desktop}-mimeapps.list")));
    let mut lists = vec![config.join("mimeapps.list")];
    lists.extend(desktops.filter(|list| list.exists()));
    lists
}

/// All that the system reads, in its order.
fn all_lists() -> Vec<PathBuf> {
    let data = data_folders();
    let mut places = vec![config_home()];
    places.extend(folders("XDG_CONFIG_DIRS", "/etc/xdg"));
    places.extend(data.iter().map(|folder| folder.join("applications")));
    let desktops = desktops();
    let mut lists = Vec::new();
    for place in places {
        for desktop in &desktops {
            lists.push(place.join(format!("{desktop}-mimeapps.list")));
        }
        lists.push(place.join("mimeapps.list"));
    }
    let older = data
        .iter()
        .map(|folder| folder.join("applications/defaults.list"));
    lists.extend(older);
    lists
}

/// Launchers also look in the last three where the variables leave them out.
fn is_installed(entry: &str) -> bool {
    let mut places = data_folders();
    places.push(under_home(".local/share"));
    places.push(under_home(".local/share/flatpak/exports/share"));
    places.push("/var/lib/flatpak/exports/share".into());
    places
        .iter()
        .any(|place| place.join("applications").join(entry).exists())
}

fn default_in<'a>(list: &'a str, mime: &str) -> Option<&'a str> {
    let lines = list.lines().map(str::trim);
    let section = lines.skip_while(|line| *line != SECTION).skip(1);
    let mut section = section.take_while(|line| !line.starts_with('['));
    let entries = section.find_map(|line| {
        let (key, entries) = line.split_once('=')?;
        (key.trim() == mime).then_some(entries)
    })?;
    entries
        .split(';')
        .map(str::trim)
        .find(|entry| !entry.is_empty())
}

fn with_defaults(list: &str, types: &[&str], entry: &str) -> String {
    let mut lines: Vec<String> = list.lines().map(str::to_owned).collect();
    let start = lines.iter().position(|line| line.trim() == SECTION);
    let start = start.unwrap_or_else(|| {
        if lines.last().is_some_and(|line| !line.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push(SECTION.to_owned());
        lines.len() - 1
    });
    let next = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['));
    let end = next.map_or(lines.len(), |next| start + 1 + next);
    let kept = lines[start + 1..end].iter().filter(|line| {
        let key = line.split('=').next().unwrap_or_default().trim();
        !types.contains(&key)
    });
    let mut section: Vec<String> = kept.cloned().collect();
    while section.last().is_some_and(|line| line.trim().is_empty()) {
        section.pop();
    }
    section.extend(types.iter().map(|mime| format!("{mime}={entry}")));
    if next.is_some() {
        section.push(String::new());
    }
    lines.splice(start + 1..end, section);
    lines.join("\n") + "\n"
}

/// With the entry `old` named `new` in every section, and only once in each line.
fn renamed(list: &str, old: &str, new: &str) -> String {
    let mut out = String::with_capacity(list.len());
    for line in list.split_inclusive('\n') {
        let (body, end) = line
            .strip_suffix('\n')
            .map_or((line, ""), |body| (body, "\n"));
        let entries = body
            .split_once('=')
            .filter(|_| !body.trim_start().starts_with(['#', '[']))
            .filter(|(_, entries)| entries.split(';').any(|entry| entry.trim() == old));
        if let Some((key, entries)) = entries {
            let mut named: Vec<&str> = Vec::new();
            for entry in entries.split(';').map(str::trim) {
                let entry = if entry == old { new } else { entry };
                if !entry.is_empty() && !named.contains(&entry) {
                    named.push(entry);
                }
            }
            out.push_str(&format!("{key}={}", named.join(";")));
            if entries.trim_end().ends_with(';') {
                out.push(';');
            }
        } else {
            out.push_str(body);
        }
        out.push_str(end);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "sample.desktop";

    #[test]
    fn an_empty_list_gets_the_section() {
        assert_eq!(
            with_defaults("", &["application/pdf", "image/png"], ENTRY),
            "[Default Applications]\napplication/pdf=sample.desktop\nimage/png=sample.desktop\n"
        );
    }

    #[test]
    fn other_entries_and_sections_stay() {
        let list = "[Added Associations]\nimage/png=gimp.desktop;\n\n[Default Applications]\napplication/pdf=evince.desktop\ntext/html=firefox.desktop\n\n[Removed Associations]\nimage/gif=eog.desktop;\n";
        assert_eq!(
            with_defaults(list, &["application/pdf", "image/png"], ENTRY),
            "[Added Associations]\nimage/png=gimp.desktop;\n\n[Default Applications]\ntext/html=firefox.desktop\napplication/pdf=sample.desktop\nimage/png=sample.desktop\n\n[Removed Associations]\nimage/gif=eog.desktop;\n"
        );
    }

    #[test]
    fn a_list_without_the_section_gets_it_at_the_end() {
        assert_eq!(
            with_defaults(
                "[Added Associations]\nimage/png=gimp.desktop;\n",
                &["image/png"],
                ENTRY
            ),
            "[Added Associations]\nimage/png=gimp.desktop;\n\n[Default Applications]\nimage/png=sample.desktop\n"
        );
    }

    #[test]
    fn setting_twice_changes_nothing() {
        let once = with_defaults("", &["image/png"], ENTRY);
        assert_eq!(with_defaults(&once, &["image/png"], ENTRY), once);
    }

    #[test]
    fn the_first_listed_default_counts() {
        let list = "[Added Associations]\nimage/png=gimp.desktop;\n[Default Applications]\nimage/png = sample.desktop;gimp.desktop;\n[Removed Associations]\nimage/gif=eog.desktop\n";
        assert_eq!(default_in(list, "image/png"), Some(ENTRY));
        assert_eq!(default_in(list, "image/gif"), None);
    }

    #[test]
    fn an_older_name_goes_from_every_section() {
        let list = "[Added Associations]\napplication/pdf=old.desktop;\nimage/png=gimp.desktop;old.desktop;\n\n[Default Applications]\napplication/pdf=old.desktop;sample.desktop\ntext/html=firefox.desktop\nimage/gif=old.desktop.bak\n# old.desktop=old.desktop\n";
        assert_eq!(
            renamed(list, "old.desktop", ENTRY),
            "[Added Associations]\napplication/pdf=sample.desktop;\nimage/png=gimp.desktop;sample.desktop;\n\n[Default Applications]\napplication/pdf=sample.desktop\ntext/html=firefox.desktop\nimage/gif=old.desktop.bak\n# old.desktop=old.desktop\n"
        );
    }
}
