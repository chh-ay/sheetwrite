//! XML as OOXML parts use it: a pull tokenizer over a stream, and the text
//! rules of both directions. Hand-written because the parts need little of
//! XML, and a worksheet is most of what an import waits for: this reader
//! gives a million cells in less time than `quick-xml` takes to tokenize them.

pub(crate) mod markup;
pub(crate) mod reader;
pub(crate) mod tag;
pub(crate) mod text;
