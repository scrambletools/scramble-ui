use std::sync::mpsc::Sender;

use windows::Foundation::TypedEventHandler;
use windows::UI::ViewManagement::{UIColorType, UISettings};

use super::Look;

pub struct Watch(#[allow(dead_code)] Option<UISettings>);

pub fn read() -> Look {
    let Ok(settings) = UISettings::new() else {
        return Look::default();
    };
    let color = |kind| {
        let color = settings.GetColorValue(kind).ok()?;
        Some([color.R, color.G, color.B])
    };
    Look {
        dark: color(UIColorType::Background)
            .map(|color| color.iter().map(|&part| u32::from(part)).sum::<u32>() < 3 * 128),
        accent: color(UIColorType::Accent),
        text_scale: settings.TextScaleFactor().map_or(1.0, |scale| scale as f32),
        animations: settings.AnimationsEnabled().ok(),
    }
}

/// Windows stops telling once `UISettings` is gone.
pub fn watch(changed: Sender<()>) -> Watch {
    let Ok(settings) = UISettings::new() else {
        return Watch(None);
    };
    let (colors, sizes, moves) = (changed.clone(), changed.clone(), changed);
    let _ = settings.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
        let _ = colors.send(());
        Ok(())
    }));
    let _ = settings.TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
        let _ = sizes.send(());
        Ok(())
    }));
    // From Windows 10 version 2004 on.
    let _ = settings.AnimationsEnabledChanged(&TypedEventHandler::new(move |_, _| {
        let _ = moves.send(());
        Ok(())
    }));
    Watch(Some(settings))
}
