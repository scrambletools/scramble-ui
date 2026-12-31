use std::path::PathBuf;

use super::{Dialog, File, Result, Saved};

const NOT_HERE: &str = "there are no dialogs here";

pub async fn files(_: Dialog, _: bool) -> Result<Vec<File>> {
    Err(NOT_HERE.to_owned())
}

pub async fn folder(_: Dialog) -> Result<Option<PathBuf>> {
    Err(NOT_HERE.to_owned())
}

pub async fn save(_: Dialog, _: String) -> Result<Option<Saved>> {
    Err(NOT_HERE.to_owned())
}
