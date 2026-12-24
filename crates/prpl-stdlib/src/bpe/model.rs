//! Validate an entire candidate before replacing any live tokenizer.
use super::{BpeModel, build_byte_tables};
use prpl_diag::native as message;
use serde_json::Value;
use std::cell::RefCell;
use std::io::Read;

const FILE_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 1 << 20;
const MAX_SYMBOL: usize = 510;

thread_local! {
    static ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Failure stage for the last tokenizer load or decode on this thread. Empty after success.
pub fn last_error() -> String {
    ERROR.with_borrow(Clone::clone)
}

fn read_model(path: &str) -> Option<Value> {
    let file = std::fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() == 0 || info.len() > FILE_LIMIT {
        return None;
    }
    let mut raw = Vec::new();
    file.take(FILE_LIMIT + 1).read_to_end(&mut raw).ok()?;
    if raw.len() as u64 != info.len() {
        return None;
    }
    serde_json::from_slice(&raw).ok()
}

fn vocabulary(root: &Value, model: &mut BpeModel) -> Result<(), String> {
    let vocab = root["vocab"].as_object().ok_or(message::BPE_VOCAB)?;
    if vocab.is_empty() || vocab.len() > MAX_ENTRIES {
        return Err(message::BPE_VOCAB.into());
    }
    for (token, value) in vocab {
        let id = value.as_i64().ok_or(message::BPE_VOCAB)?;
        if usize::try_from(id).map_or(true, |index| index >= vocab.len())
            || token.is_empty()
            || token.len() > MAX_SYMBOL
            || token.contains('\0')
            || model.id_to_tok.insert(id, token.clone()).is_some()
        {
            return Err(message::BPE_VOCAB.into());
        }
        model.vocab.insert(token.clone(), id);
    }
    if root.get("type").is_some()
        && build_byte_tables()
            .0
            .iter()
            .any(|b| !model.vocab.contains_key(b))
    {
        return Err(message::BPE_VOCAB.into());
    }
    Ok(())
}

fn pair(value: &Value) -> Option<(&str, &str)> {
    if let Some([a, b]) = value.as_array().map(Vec::as_slice) {
        return Some((a.as_str()?, b.as_str()?));
    }
    value.as_str()?.split_once(' ')
}

fn add_merge(model: &mut BpeModel, value: &Value, rank: usize) -> Option<()> {
    let (a, b) = pair(value)?;
    let left = *model.vocab.get(a)?;
    let right = *model.vocab.get(b)?;
    let merged = *model.vocab.get(&format!("{a}{b}"))?;
    if model.merges.insert((left, right), (rank, merged)).is_some() {
        return None;
    }
    Some(())
}

fn candidate(doc: &Value) -> Result<BpeModel, String> {
    let root = doc.get("model").unwrap_or(doc);
    if root.get("type").is_some_and(|kind| kind != "BPE") {
        return Err(message::BPE_TYPE.into());
    }
    let mut model = BpeModel::new();
    vocabulary(root, &mut model)?;
    let merges = root["merges"].as_array().ok_or(message::BPE_MERGES)?;
    if merges.len() > MAX_ENTRIES {
        return Err(message::BPE_MERGES.into());
    }
    for (rank, item) in merges.iter().enumerate() {
        if add_merge(&mut model, item, rank).is_none() {
            let stage = format!("{}[{rank}]", message::BPE_MERGES);
            return Err(stage);
        }
    }
    super::pipeline::configure(doc, &mut model)?;
    Ok(model)
}

pub(super) fn set_error(path: &str) {
    ERROR.with_borrow_mut(|text| path.clone_into(text));
}

pub(super) fn load(path: &str) -> Option<BpeModel> {
    let result = read_model(path)
        .ok_or_else(|| message::BPE_FILE.to_owned())
        .and_then(|doc| candidate(&doc));
    ERROR.with_borrow_mut(|path| *path = result.as_ref().err().cloned().unwrap_or_default());
    result.ok()
}
