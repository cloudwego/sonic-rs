use super::Parser;
use crate::{
    config::DeserializeCfg, error::make_error, reader::Reader, JsonInput, OwnedLazyValue, Read,
    Result, Value,
};

/// Parse one complete JSON document directly into an owned DOM.
///
/// ```
/// let value = sonic_rs::parse_value(r#"{"items":[1,2]}"#)?;
/// assert_eq!(value["items"][1], 2);
/// # Ok::<(), sonic_rs::Error>(())
/// ```
pub fn parse_value<'de>(input: impl JsonInput<'de>) -> Result<Value> {
    let read = Read::new(input.to_u8_slice(), input.need_utf8_valid());
    let mut parser = Parser::for_document(read)?;
    let value = parser.read_root_value()?;
    parser.finish_document()?;
    Ok(value)
}

/// Parse one complete JSON document into an owned lazy value, retaining raw JSON
/// for containers until their contents are accessed.
///
/// ```
/// let value = sonic_rs::parse_owned_lazy_value("[1,  2]")?;
/// assert_eq!(sonic_rs::to_string(&value)?, "[1,  2]");
/// # Ok::<(), sonic_rs::Error>(())
/// ```
pub fn parse_owned_lazy_value<'de>(input: impl JsonInput<'de>) -> Result<OwnedLazyValue> {
    // Byte inputs need validation before they can back a FastStr. String inputs
    // can retain their original shared backing when the reader takes a subslice.
    let read = if input.need_utf8_valid() {
        Read::new(input.to_u8_slice(), true)
    } else {
        Read::from(input)
    };
    let mut parser = Parser::for_document(read)?;
    let value = parser.get_owned_lazyvalue(true)?;
    parser.finish_document()?;
    Ok(value)
}

impl<'de, R: Reader<'de>> Parser<R> {
    pub(crate) fn for_document(read: R) -> Result<Self> {
        let len = read.as_u8_slice().len();
        if len > u32::MAX as usize {
            return Err(make_error(format!(
                "Only support JSON less than 4 GB, the input JSON is too large here, len is {len}"
            )));
        }
        Ok(Self::new(read).with_config(DeserializeCfg {
            use_rawnumber: cfg!(feature = "arbitrary_precision"),
            utf8_lossy: cfg!(feature = "utf8_lossy"),
        }))
    }

    pub(crate) fn finish_document(&mut self) -> Result<()> {
        self.parse_trailing()?;
        self.read.check_utf8_final()
    }

    pub(crate) fn read_root_value(&mut self) -> Result<Value> {
        let mut val = Value::new();
        // will parse the JSON inplace
        let cfg = self.cfg;
        let json = self.read.as_u8_slice();

        // get n to check trailing characters in later
        if cfg.utf8_lossy && self.read.next_invalid_utf8() != usize::MAX {
            // repr the invalid utf8, not need to care about the invalid UTF8 char in non-string
            // parts, it will cause errors when parsing.
            let lossy = String::from_utf8_lossy(json);
            let n = val.parse_with_padding(lossy.as_bytes(), cfg)?;
            // Map byte offset `n` in `lossy` (where each invalid UTF-8 chunk expanded to
            // the 3-byte U+FFFD) back to the exact byte offset in `json`.
            let consumed = map_lossy_offset(json, n, lossy.len());
            self.read.eat(consumed);
            // the invalid UTF-8 inside the value has been replaced: look for it only in the
            // part that is still to be read (if any; past the end is reported as EOF)
            if consumed <= json.len() {
                self.read.check_invalid_utf8();
            }
        } else {
            let invalid_pos = self.read.next_invalid_utf8();
            if invalid_pos != usize::MAX {
                // Only feed the valid UTF-8 prefix into `parse_with_padding` so
                // `from_utf8_unchecked` inside string parsing NEVER observes invalid
                // UTF-8 bytes before returning an error.
                let valid_prefix = &json[..invalid_pos.min(json.len())];
                match val.parse_with_padding(valid_prefix, cfg) {
                    Ok(n) => {
                        if n > valid_prefix.len() {
                            self.read.check_utf8_final()?;
                        }
                        self.read.eat(n);
                    }
                    Err(err) => {
                        if err.is_eof() || err.offset() >= valid_prefix.len() {
                            self.read.check_utf8_final()?;
                        }
                        return Err(err);
                    }
                }
            } else {
                let n = val.parse_with_padding(json, cfg)?;
                self.read.eat(n);
            }
        }
        Ok(val)
    }
}

fn map_lossy_offset(json: &[u8], lossy_offset: usize, lossy_len: usize) -> usize {
    if lossy_offset >= lossy_len {
        return json.len() + (lossy_offset - lossy_len);
    }
    let mut l_pos = 0usize;
    let mut j_pos = 0usize;
    for chunk in json.utf8_chunks() {
        let vlen = chunk.valid().len();
        if lossy_offset <= l_pos + vlen {
            return j_pos + (lossy_offset - l_pos);
        }
        l_pos += vlen;
        j_pos += vlen;
        let ilen = chunk.invalid().len();
        if ilen > 0 {
            if lossy_offset <= l_pos + 3 {
                return j_pos;
            }
            l_pos += 3;
            j_pos += ilen;
        }
    }
    json.len()
}
