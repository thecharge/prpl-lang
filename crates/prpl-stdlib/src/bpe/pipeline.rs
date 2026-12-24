//! Only the reviewed split rules are accepted.
use super::BpeModel;
use prpl_diag::native as message;
use serde_json::Value;

pub(super) const END: &str = "<|endoftext|>";
const PATTERN: &str =
    r" ?[A-Za-z_][A-Za-z0-9_]*| ?[0-9]+| ?[^ \t\n\r\f\vA-Za-z0-9_]+|[ \t\n\r\f\v]+";

fn stage(path: &str, i: usize) -> String {
    format!("{path}[{i}]")
}

fn split(x: &Value) -> bool {
    x["type"] == "Split"
        && x["pattern"]["Regex"] == PATTERN
        && x["behavior"] == "Isolated"
        && x["invert"] == false
}

fn byte_level(x: &Value) -> bool {
    x["type"] == "ByteLevel" && x["add_prefix_space"] == false && x["use_regex"] == false
}

fn sequence(pt: &Value) -> Result<(), String> {
    let list = pt["pretokenizers"].as_array().ok_or(message::BPE_STAGES)?;
    if !list.first().is_some_and(split) {
        return Err(stage(message::BPE_STAGES, 0));
    }
    if !list.get(1).is_some_and(byte_level) {
        return Err(stage(message::BPE_STAGES, 1));
    }
    if list.len() != 2 {
        return Err(stage(message::BPE_STAGES, 2));
    }
    Ok(())
}

fn special(doc: &Value, model: &mut BpeModel) -> Result<(), String> {
    if doc["added_tokens"].is_null() {
        return Ok(());
    }
    let list = doc["added_tokens"].as_array().ok_or(message::BPE_SPECIAL)?;
    for (i, t) in list.iter().enumerate() {
        let valid = i == 0
            && model.gpt2_contractions
            && t["special"] == true
            && t["content"] == END
            && t["single_word"] == false
            && t["lstrip"] == false
            && t["rstrip"] == false
            && t["id"]
                .as_i64()
                .is_some_and(|id| model.vocab.get(END) == Some(&id));
        if !valid {
            return Err(stage(message::BPE_SPECIAL, i));
        }
        model.special = t["id"].as_i64();
    }
    Ok(())
}

fn pretokenizer(pt: &Value, model: &mut BpeModel) -> Result<(), String> {
    if !pt.is_null() {
        match pt["type"].as_str() {
            Some("Sequence") => sequence(pt)?,
            Some("ByteLevel") if byte_level(pt) => model.whole = true,
            Some("ByteLevel")
                if pt["add_prefix_space"] == false
                    && (pt["use_regex"].is_null() || pt["use_regex"] == true) =>
            {
                model.gpt2_contractions = true;
            }
            _ => return Err(message::BPE_PRE.into()),
        }
    }
    Ok(())
}

pub(super) fn configure(doc: &Value, model: &mut BpeModel) -> Result<(), String> {
    for path in [message::BPE_PADDING, message::BPE_TRUNCATE] {
        if !doc[path].is_null() {
            return Err(path.to_string());
        }
    }
    if !doc["decoder"].is_null() && doc["decoder"]["type"] != "ByteLevel" {
        return Err(message::BPE_DECODER.into());
    }
    pretokenizer(&doc["pre_tokenizer"], model)?;
    if !doc["normalizer"].is_null() {
        if !model.whole || doc["normalizer"]["type"] != "NFC" {
            return Err(message::BPE_NORMALIZER.into());
        }
        model.nfc = true;
    }
    let pp = &doc["post_processor"];
    if !(pp.is_null()
        || model.gpt2_contractions && pp["type"] == "ByteLevel" && pp["trim_offsets"] == false)
    {
        return Err(message::BPE_POST.into());
    }
    special(doc, model)
}
