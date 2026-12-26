//! Saved queries as text in Power Query's language, and back.

use std::mem;

use sheetwrite_base::number::number_conversion::u32_from_usize;
use sheetwrite_document::query::SavedQuery;
use sheetwrite_document::record::from_json;
use sheetwrite_document::record::to_json;
use sheetwrite_queries::{emit_section, import_section, Diagnostic, Loss, Unsupported};
use wasm_bindgen::prelude::*;

use crate::{invalid_definition, thrown};

/// Where Excel runs a query differently. Without a step, it is the source or the whole query.
#[wasm_bindgen]
#[derive(Debug)]
pub struct QueryLoss {
    loss: Loss,
}

#[wasm_bindgen]
impl QueryLoss {
    #[wasm_bindgen(getter, js_name = query)]
    #[must_use]
    pub fn query(&self) -> u32 {
        u32_from_usize(self.loss.query)
    }

    #[wasm_bindgen(getter, js_name = step)]
    #[must_use]
    pub fn step(&self) -> Option<u32> {
        self.loss.step.map(u32_from_usize)
    }

    #[wasm_bindgen(getter, js_name = code)]
    #[must_use]
    pub fn code(&self) -> String {
        self.loss.code.to_owned()
    }
}

fn exported(losses: Vec<Loss>) -> Vec<QueryLoss> {
    losses.into_iter().map(|loss| QueryLoss { loss }).collect()
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct PowerQuerySection {
    text: String,
    members: Vec<String>,
    losses: Vec<Loss>,
}

#[wasm_bindgen]
impl PowerQuerySection {
    #[wasm_bindgen(js_name = takeText)]
    pub fn take_text(&mut self) -> String {
        mem::take(&mut self.text)
    }

    /// The name of each query in the section, in the order they were given.
    #[wasm_bindgen(js_name = takeMembers)]
    pub fn take_members(&mut self) -> Vec<String> {
        mem::take(&mut self.members)
    }

    #[wasm_bindgen(js_name = takeLosses)]
    pub fn take_losses(&mut self) -> Vec<QueryLoss> {
        exported(mem::take(&mut self.losses))
    }
}

/// `queries` holds the document's JSON of one saved query each.
#[wasm_bindgen(js_name = emitPowerQuery)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen passes a list of strings only by value"
)]
pub fn emit_power_query(queries: Vec<String>) -> Result<PowerQuerySection, JsValue> {
    let saved: Vec<SavedQuery> = queries
        .iter()
        .map(|query| from_json(query))
        .collect::<Result<_, _>>()
        .map_err(|error| invalid_definition(&error))?;
    let section = emit_section(&saved);

    Ok(PowerQuerySection {
        text: section.text,
        members: section.members,
        losses: section.losses,
    })
}

/// A member of the section that is no saved query, and stays text.
#[wasm_bindgen]
#[derive(Debug)]
pub struct UnsupportedMember {
    entry: Unsupported,
}

#[wasm_bindgen]
impl UnsupportedMember {
    #[wasm_bindgen(getter, js_name = member)]
    #[must_use]
    pub fn member(&self) -> String {
        self.entry.member.clone()
    }

    #[wasm_bindgen(getter, js_name = reason)]
    #[must_use]
    pub fn reason(&self) -> String {
        self.entry.reason.to_owned()
    }

    #[wasm_bindgen(getter, js_name = detail)]
    #[must_use]
    pub fn detail(&self) -> String {
        self.entry.detail.clone()
    }

    /// Where its text starts, in bytes of UTF-8.
    #[wasm_bindgen(getter, js_name = start)]
    #[must_use]
    pub fn start(&self) -> u32 {
        u32_from_usize(self.entry.span.start)
    }

    #[wasm_bindgen(getter, js_name = end)]
    #[must_use]
    pub fn end(&self) -> u32 {
        u32_from_usize(self.entry.span.end)
    }
}

#[wasm_bindgen]
#[derive(Debug)]
pub struct PowerQueryImport {
    queries: Vec<SavedQuery>,
    losses: Vec<Loss>,
    unsupported: Vec<Unsupported>,
}

#[wasm_bindgen]
impl PowerQueryImport {
    /// The document's JSON of each saved query.
    #[wasm_bindgen(js_name = takeQueries)]
    pub fn take_queries(&mut self) -> Vec<String> {
        mem::take(&mut self.queries).iter().map(to_json).collect()
    }

    #[wasm_bindgen(js_name = takeLosses)]
    pub fn take_losses(&mut self) -> Vec<QueryLoss> {
        exported(mem::take(&mut self.losses))
    }

    #[wasm_bindgen(js_name = takeUnsupported)]
    pub fn take_unsupported(&mut self) -> Vec<UnsupportedMember> {
        let entries = mem::take(&mut self.unsupported).into_iter();
        entries.map(|entry| UnsupportedMember { entry }).collect()
    }
}

#[wasm_bindgen(js_name = importPowerQuery)]
pub fn import_power_query(text: &str) -> Result<PowerQueryImport, JsValue> {
    let section = import_section(text).map_err(|reason| thrown(Diagnostic::new(reason)))?;

    Ok(PowerQueryImport {
        queries: section.queries,
        losses: section.losses,
        unsupported: section.unsupported,
    })
}
