//! From the desktop's portal, which the common desktops have, also for an app in Flatpak.

use std::collections::HashMap;
use std::pin::pin;
use std::sync::mpsc::Sender;

use ashpd::desktop::settings::{
    ACCENT_COLOR_SCHEME_KEY, APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY, Namespace, REDUCED_MOTION_KEY,
    Settings,
};
use ashpd::zbus::block_on;
use ashpd::zbus::zvariant::OwnedValue;
use futures_channel::oneshot;
use futures_util::StreamExt;
use futures_util::future::{Either, select};

use super::Look;

const INTERFACE: &str = "org.gnome.desktop.interface";
const NAMESPACES: [&str; 2] = [APPEARANCE_NAMESPACE, INTERFACE];

pub struct Watch(#[allow(dead_code)] oneshot::Sender<()>);

pub fn read() -> Look {
    let all = block_on(async {
        let settings = Settings::new().await.ok()?;
        settings.read_all(&NAMESPACES).await.ok()
    });
    all.as_ref().map(look).unwrap_or_default()
}

fn look(all: &HashMap<String, Namespace>) -> Look {
    let whole = |key| u32::try_from(value(all, APPEARANCE_NAMESPACE, key)?).ok();
    let stays_still = whole(REDUCED_MOTION_KEY).map(|chosen| chosen == 1);
    let moves = value(all, INTERFACE, "enable-animations").and_then(|set| bool::try_from(set).ok());
    Look {
        dark: match whole(COLOR_SCHEME_KEY) {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        },
        accent: value(all, APPEARANCE_NAMESPACE, ACCENT_COLOR_SCHEME_KEY).and_then(accent),
        text_scale: value(all, INTERFACE, "text-scaling-factor")
            .and_then(|set| f64::try_from(set).ok())
            .map_or(1.0, |scale| scale as f32),
        animations: match (stays_still, moves) {
            (Some(true), _) => Some(false),
            (_, Some(moves)) => Some(moves),
            (stays_still, None) => stays_still.map(|still| !still),
        },
    }
}

fn value<'a>(
    all: &'a HashMap<String, Namespace>,
    namespace: &str,
    key: &str,
) -> Option<&'a OwnedValue> {
    all.get(namespace)?.get(key)
}

/// A desktop without an accent color gives numbers out of range.
fn accent(value: &OwnedValue) -> Option<[u8; 3]> {
    let color = <(f64, f64, f64)>::try_from(value.try_clone().ok()?).ok()?;
    let color = [color.0, color.1, color.2];
    let is_set = color.iter().all(|part| (0.0..=1.0).contains(part));
    is_set.then(|| color.map(|part| (part * 255.0).round() as u8))
}

pub fn watch(changed: Sender<()>) -> Watch {
    let (sender, mut stopped) = oneshot::channel();
    let _ = std::thread::Builder::new()
        .name("portal-settings".into())
        .spawn(move || {
            block_on(async {
                let Ok(settings) = Settings::new().await else {
                    return;
                };
                let Ok(changes) = settings.receive_setting_changed().await else {
                    return;
                };
                let mut changes = pin!(changes);
                while let Either::Left((Some(setting), _)) =
                    select(changes.next(), &mut stopped).await
                {
                    if NAMESPACES.contains(&setting.namespace()) && changed.send(()).is_err() {
                        return;
                    }
                }
            });
        });
    Watch(sender)
}

#[cfg(test)]
mod tests {
    use ashpd::zbus::zvariant::Value;

    use super::*;

    fn all(settings: &[(&str, &str, Value<'_>)]) -> HashMap<String, Namespace> {
        let mut all = HashMap::<String, Namespace>::new();
        for (namespace, key, value) in settings {
            let value = value.try_to_owned().unwrap();
            all.entry((*namespace).to_owned())
                .or_default()
                .insert((*key).to_owned(), value);
        }
        all
    }

    #[test]
    fn a_desktop_that_says_nothing_looks_as_usual() {
        assert_eq!(look(&all(&[])), Look::default());
        let none = [
            (APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY, Value::from(0u32)),
            (
                APPEARANCE_NAMESPACE,
                ACCENT_COLOR_SCHEME_KEY,
                Value::from((-1.0, -1.0, -1.0)),
            ),
        ];
        assert_eq!(look(&all(&none)), Look::default());
    }

    #[test]
    fn what_the_person_chose_is_told() {
        let chosen = [
            (APPEARANCE_NAMESPACE, COLOR_SCHEME_KEY, Value::from(1u32)),
            (
                APPEARANCE_NAMESPACE,
                ACCENT_COLOR_SCHEME_KEY,
                Value::from((1.0, 0.5, 0.0)),
            ),
            (INTERFACE, "text-scaling-factor", Value::from(1.25)),
            (INTERFACE, "enable-animations", Value::from(true)),
        ];
        let expected = Look {
            dark: Some(true),
            accent: Some([255, 128, 0]),
            text_scale: 1.25,
            animations: Some(true),
        };
        assert_eq!(look(&all(&chosen)), expected);
        let mut still = all(&chosen);
        still
            .get_mut(APPEARANCE_NAMESPACE)
            .unwrap()
            .insert(REDUCED_MOTION_KEY.into(), OwnedValue::from(1u32));
        assert_eq!(look(&still).animations, Some(false));
    }
}
