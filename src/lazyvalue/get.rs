use bytes::Bytes;
use faststr::FastStr;

use super::LazyValue;
use crate::{
    error::Result,
    index::Index,
    input::JsonInput,
    parser::Parser,
    pointer::PointerTree,
    reader::{Read, Reader},
    util::utf8::from_utf8,
};

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Safety
///
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
///
/// # Examples
/// ```
/// # use sonic_rs::get_from_str_unchecked;
///
/// // get from the &[&str]
/// let lv = unsafe { get_from_str_unchecked(r#"{"a": 1}"#, &["a"]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "1");
///
/// // get from the &[usize]
/// let lv = unsafe { get_from_str_unchecked(r#"[0, 1, "two"]"#, &[2]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// // get from pointer!
/// use sonic_rs::pointer;
/// let lv =
///     unsafe { get_from_str_unchecked(r#"{"a": [0, 1, "two"]}"#, &pointer!["a", 2]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// // not found the field "a"
/// let lv = unsafe { get_from_str_unchecked(r#"{"a": 1}"#, &["b"]) };
/// assert!(lv.unwrap_err().is_not_found());
///
/// // the type of JSON is unmatched, expect it is a object
/// let lv = unsafe { get_from_str_unchecked(r#"[1, 2, 3]"#, &["b"]) };
/// assert!(lv.unwrap_err().is_unmatched_type());
/// ```
pub unsafe fn get_from_str_unchecked<Path: IntoIterator>(
    json: &str,
    path: Path,
) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get_unchecked(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Safety
///
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
pub unsafe fn get_from_bytes_unchecked<Path: IntoIterator>(
    json: &Bytes,
    path: Path,
) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get_unchecked(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Safety
///
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
///
/// # Examples
///
/// ```
/// # use sonic_rs::get_from_faststr_unchecked;
///
/// // get from the &[&str]
/// let fs = faststr::FastStr::new(r#"{"a": 1}"#);
/// let lv = unsafe { get_from_faststr_unchecked(&fs, &["a"]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "1");
///
/// // not found the field "a"
/// let lv = unsafe { get_from_faststr_unchecked(&fs, &["b"]) };
/// assert!(lv.unwrap_err().is_not_found());
///
/// // get from the &[usize]
/// let fs = faststr::FastStr::new(r#"[0, 1, "two"]"#);
/// let lv = unsafe { get_from_faststr_unchecked(&fs, &[2]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// // get from pointer!
/// use sonic_rs::pointer;
/// let fs = faststr::FastStr::new(r#"{"a": [0, 1, "two"]}"#);
/// let lv = unsafe { get_from_faststr_unchecked(&fs, &pointer!["a", 2]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// /// the type of JSON is unmatched, expect it is a object
/// let lv = unsafe { get_from_faststr_unchecked(&fs, &pointer!["a", "get key from array"]) };
/// assert!(lv.unwrap_err().is_unmatched_type());
/// ```
pub unsafe fn get_from_faststr_unchecked<Path: IntoIterator>(
    json: &FastStr,
    path: Path,
) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get_unchecked(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Safety
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
pub unsafe fn get_from_slice_unchecked<Path: IntoIterator>(
    json: &[u8],
    path: Path,
) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get_unchecked(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// The input `json` is allowed to be `&FastStr`, `&[u8]`, `&str`, `&String` or `&bytes::Bytes`.
///
/// # Safety
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
///
/// # Examples
/// ```
/// use faststr::FastStr;
/// use sonic_rs::get_unchecked;
///
/// let lv = unsafe { get_unchecked(r#"{"a": 1}"#, &["a"]).unwrap() };
/// assert_eq!(lv.as_raw_str(), "1");
///
/// /// not found the field "a"
/// let fs = FastStr::new(r#"{"a": 1}"#);
/// let lv = unsafe { get_unchecked(&fs, &["b"]) };
/// assert!(lv.unwrap_err().is_not_found());
/// ```
pub unsafe fn get_unchecked<'de, Input, Path: IntoIterator>(
    json: Input,
    path: Path,
) -> Result<LazyValue<'de>>
where
    Input: JsonInput<'de>,
    Path::Item: Index,
{
    let slice = json.to_u8_slice();
    let reader = Read::new(slice, false);
    let mut parser = Parser::new(reader);
    let (sub, status) = parser.get_from_with_iter(path, false)?;
    Ok(LazyValue::new(json.from_subset(sub), status.into()))
}

/// get_many returns multiple fields from the `PointerTree`.
///
/// The result is a `Result<Vec<Option<LazyValue>>>`. The order of the `Vec` is same as the order of
/// the tree.
///
/// If a key is unknown, the value at the corresponding position in `Vec` will be None.
/// If json is invalid, or the field not be found, it will return a err.
///
/// # Safety
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
///
/// # Examples
/// ```
/// # use sonic_rs::pointer;
/// # use sonic_rs::PointerTree;
///
/// let json = r#"
/// {"u": 123, "a": {"b" : {"c": [null, "found"]}}}"#;
///
/// // build a pointer tree, representing multiple json path
/// let mut tree = PointerTree::new();
///
/// tree.add_path(&["u"]);
/// tree.add_path(&["unknown_key"]);
/// tree.add_path(&pointer!["a", "b", "c", 1]);
///
/// let nodes = unsafe { sonic_rs::get_many_unchecked(json, &tree) };
///
/// match nodes {
///     Ok(vals) => {
///         assert_eq!(vals[0].as_ref().unwrap().as_raw_str(), "123");
///         assert!(vals[1].is_none());
///         assert_eq!(vals[2].as_ref().unwrap().as_raw_str(), "\"found\"");
///     }
///     Err(e) => {
///         panic!("err: {:?}", e)
///     }
/// }
/// ```
pub unsafe fn get_many_unchecked<'de, Input>(
    json: Input,
    tree: &PointerTree,
) -> Result<Vec<Option<LazyValue<'de>>>>
where
    Input: JsonInput<'de>,
{
    let slice = json.to_u8_slice();
    let reader = Read::new(slice, false);
    let mut parser = Parser::new(reader);
    parser.get_many(tree, false, false)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Examples
/// ```
/// # use sonic_rs::get_from_str;
///
/// // get from the &[&str]
/// let lv = get_from_str(r#"{"a": 1}"#, &["a"]).unwrap();
/// assert_eq!(lv.as_raw_str(), "1");
///
/// // get from the &[usize]
/// let lv = get_from_str(r#"[0, 1, "two"]"#, &[2]).unwrap();
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// // get from pointer!
/// use sonic_rs::pointer;
/// let lv = get_from_str(r#"{"a": [0, 1, "two"]}"#, &pointer!["a", 2]).unwrap();
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// // not found the field "a"
/// let lv = get_from_str(r#"{"a": 1}"#, &["b"]);
/// assert!(lv.unwrap_err().is_not_found());
///
/// // the type of JSON is unmatched, expect it is a object
/// let lv = get_from_str(r#"[1, 2, 3]"#, &["b"]);
/// assert!(lv.unwrap_err().is_unmatched_type());
/// ```
pub fn get_from_str<Path: IntoIterator>(json: &str, path: Path) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Examples
/// ```
/// use sonic_rs::get_from_slice;
/// let lv = get_from_slice(br#"{"a": 1}"#, &["a"]).unwrap();
/// assert_eq!(lv.as_raw_str(), "1");
///
/// /// not found the field "a"
/// let lv = get_from_slice(br#"{"a": 1}"#, &["b"]);
/// assert!(lv.is_err());
/// ```
pub fn get_from_slice<Path: IntoIterator>(json: &[u8], path: Path) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Examples
/// ```
/// # use sonic_rs::get_from_bytes;
/// use bytes::Bytes;
///
/// let bs = Bytes::from(r#"{"a": 1}"#);
/// let lv = get_from_bytes(&bs, &["a"]).unwrap();
///
/// assert_eq!(lv.as_raw_str(), "1");
///
/// /// not found the field "a"
/// let lv = get_from_bytes(&bs, &["b"]);
/// assert!(lv.is_err());
/// ```
pub fn get_from_bytes<Path: IntoIterator>(json: &Bytes, path: Path) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// # Examples
///
/// ```
/// # use sonic_rs::get_from_faststr;
///
/// // get from the &[&str]
/// let fs = faststr::FastStr::new(r#"{"a": 1}"#);
/// let lv = get_from_faststr(&fs, &["a"]).unwrap();
/// assert_eq!(lv.as_raw_str(), "1");
///
/// // not found the field "a"
/// let lv = get_from_faststr(&fs, &["b"]);
/// assert!(lv.unwrap_err().is_not_found());
///
/// // get from the &[usize]
/// let fs = faststr::FastStr::new(r#"[0, 1, "two"]"#);
/// let lv = get_from_faststr(&fs, &[2]).unwrap();
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// // get from pointer!
/// use sonic_rs::pointer;
/// let fs = faststr::FastStr::new(r#"{"a": [0, 1, "two"]}"#);
/// let lv = get_from_faststr(&fs, &pointer!["a", 2]).unwrap();
/// assert_eq!(lv.as_raw_str(), "\"two\"");
///
/// /// the type of JSON is unmatched, expect it is a object
/// let lv = get_from_faststr(&fs, &pointer!["a", "get key from array"]);
/// assert!(lv.unwrap_err().is_unmatched_type());
/// ```
pub fn get_from_faststr<Path: IntoIterator>(json: &FastStr, path: Path) -> Result<LazyValue<'_>>
where
    Path::Item: Index,
{
    get(json, path)
}

/// Gets a field from a `path`. And return it as a [`Result<LazyValue>`][crate::LazyValue].
///
/// If not found, return an error. If the `path` is empty, return the whole JSON as a `LazyValue`.
///
/// The `Item` of the `path` should implement the [`Index`][crate::index::Index] trait.
///
/// The input `json` is allowed to be `&FastStr`, `&[u8]`, `&str`, `&String` or `&bytes::Bytes`.
///
/// # Safety
/// The JSON must be valid and well-formed, otherwise it may return unexpected result.
///
/// # Examples
/// ```
/// use bytes::Bytes;
/// use faststr::FastStr;
/// use sonic_rs::get;
///
/// let lv = get(r#"{"a": 1}"#, &["a"]).unwrap();
/// assert_eq!(lv.as_raw_str(), "1");
///
/// /// not found the field "a"
/// let fs = FastStr::new(r#"{"a": 1}"#);
/// let lv = get(&fs, &["b"]);
/// assert!(lv.is_err());
///
/// /// the JSON is invalid
/// let b = Bytes::from(r#"{"a": tru }"#);
/// let lv = get(&b, &["a"]);
/// assert!(lv.is_err());
/// ```
pub fn get<'de, Input, Path: IntoIterator>(json: Input, path: Path) -> Result<LazyValue<'de>>
where
    Input: JsonInput<'de>,
    Path::Item: Index,
{
    let slice = json.to_u8_slice();
    let reader = Read::new(slice, false);
    let mut parser = Parser::new(reader);
    let (sub, status) = parser.get_from_with_iter(path, true)?;
    // validate only the consumed prefix (O(consumed), not O(total input)) before `from_subset`
    let index = parser.read.index();
    if json.need_utf8_valid() {
        from_utf8(&slice[..index])?;
    }
    let lv = LazyValue::new(json.from_subset(sub), status.into());
    Ok(lv)
}

/// Like [`get`], using caller-provided scratch storage for escaped keys.
///
/// The scratch buffer is cleared before lookup and can retain its capacity
/// across calls. An empty buffer needs no allocation for unescaped keys.
/// The returned value borrows the input, independently of the scratch buffer.
pub fn get_with_scratch<'de, Input, Path: IntoIterator>(
    json: Input,
    path: Path,
    scratch: &mut Vec<u8>,
) -> Result<LazyValue<'de>>
where
    Input: JsonInput<'de>,
    Path::Item: Index,
{
    let slice = json.to_u8_slice();
    let reader = Read::new(slice, false);
    let mut parser = Parser::new(reader);
    let (sub, status) = parser.get_from_with_scratch(path, true, scratch)?;
    let index = parser.read.index();
    if json.need_utf8_valid() {
        from_utf8(&slice[..index])?;
    }
    Ok(LazyValue::new(json.from_subset(sub), status.into()))
}

/// get_many returns multiple fields from the [`PointerTree`].
///
/// The result is a `Result<Vec<Option<LazyValue>>>`. The order of the `Vec` is same as the order of
/// the tree.
///
/// If a key is unknown, the value at the corresponding position in `Vec` will be None.  
/// If json is invalid, or the field not be found, it will return a err.
///
/// # Examples
/// ```
/// # use sonic_rs::pointer;
/// # use sonic_rs::PointerTree;
///
/// let json = r#"
/// {"u": 123, "a": {"b" : {"c": [null, "found"]}}}"#;
///
/// // build a pointer tree, representing multiple json path
/// let mut tree = PointerTree::new();
///
/// tree.add_path(&["u"]);
/// tree.add_path(&["unknown_key"]);
/// tree.add_path(&pointer!["a", "b", "c", 1]);
///
/// let nodes = unsafe { sonic_rs::get_many(json, &tree) };
///
/// match nodes {
///     Ok(vals) => {
///         assert_eq!(vals[0].as_ref().unwrap().as_raw_str(), "123");
///         assert!(vals[1].is_none());
///         assert_eq!(vals[2].as_ref().unwrap().as_raw_str(), "\"found\"");
///     }
///     Err(e) => {
///         panic!("err: {:?}", e)
///     }
/// }
/// ```
pub fn get_many<'de, Input>(json: Input, tree: &PointerTree) -> Result<Vec<Option<LazyValue<'de>>>>
where
    Input: JsonInput<'de>,
{
    let slice = json.to_u8_slice();
    let reader = Read::new(slice, false);
    let mut parser = Parser::new(reader);
    let nodes = parser.get_many(tree, true, json.need_utf8_valid())?;

    // validate only the consumed prefix (O(consumed), not O(total input))
    let index = parser.read.index();
    if json.need_utf8_valid() {
        from_utf8(&slice[..index])?;
    }
    Ok(nodes)
}

/// Extract multiple fields like [`get_many`] into caller-provided storage.
///
/// The output slice must contain exactly [`PointerTree::size`] entries.
/// Its entries are reset before lookup and missing keys remain `None`.
/// All entries are cleared if an error occurs. The scratch buffer retains its
/// capacity across calls and is used only to decode escaped keys. The output
/// values borrow the original input and do not borrow the scratch buffer.
///
/// # Examples
///
/// ```
/// use sonic_rs::{get_many_into, LazyValue, PointerTree};
///
/// let mut tree = PointerTree::new();
/// tree.add_path(["value"]);
/// tree.add_path(["status"]);
/// let mut scratch = Vec::new();
/// let mut values: [Option<LazyValue<'_>>; 2] = [None, None];
/// get_many_into(
///     r#"{"value":7,"status":200}"#,
///     &tree,
///     &mut values,
///     &mut scratch,
/// )
/// .unwrap();
/// assert_eq!(values[0].as_ref().unwrap().as_raw_str(), "7");
/// assert_eq!(values[1].as_ref().unwrap().as_raw_str(), "200");
/// ```
pub fn get_many_into<'de, Input>(
    json: Input,
    tree: &PointerTree,
    out: &mut [Option<LazyValue<'de>>],
    scratch: &mut Vec<u8>,
) -> Result<()>
where
    Input: JsonInput<'de>,
{
    let slice = json.to_u8_slice();
    let reader = Read::new(slice, false);
    let mut parser = Parser::new(reader);
    let result = parser
        .get_many_into(tree, out, scratch, json.need_utf8_valid())
        .and_then(|()| {
            let index = parser.read.index();
            if json.need_utf8_valid() {
                from_utf8(&slice[..index])?;
            }
            Ok(())
        });
    if result.is_err() {
        out.fill_with(|| None);
    }
    result
}

#[cfg(test)]
mod test {
    use std::str::{from_utf8_unchecked, FromStr};

    use super::*;
    use crate::{pointer, JsonPointer};

    fn test_get_ok(json: &str, path: &JsonPointer, expect: &str) {
        // get from str
        let out = unsafe { get_from_str_unchecked(json, path).unwrap() };
        assert_eq!(out.as_raw_str(), expect);
        let out = get_from_str(json, path).unwrap();
        assert_eq!(out.as_raw_str(), expect);

        // get from slice
        let out = unsafe { get_from_slice_unchecked(json.as_bytes(), path).unwrap() };
        assert_eq!(out.as_raw_str(), expect);
        let out = get_from_slice(json.as_bytes(), path).unwrap();
        assert_eq!(out.as_raw_str(), expect);

        // get from bytes
        let bytes = Bytes::copy_from_slice(json.as_bytes());
        let out = unsafe { get_from_bytes_unchecked(&bytes, path).unwrap() };
        assert_eq!(out.as_raw_str(), expect);
        let out = get_from_bytes(&bytes, path).unwrap();
        assert_eq!(out.as_raw_str(), expect);

        // get from FastStr
        let fstr = faststr::FastStr::from_str(json).unwrap();
        let out = unsafe { get_from_faststr_unchecked(&fstr, path).unwrap() };
        assert_eq!(out.as_raw_str(), expect);
        let out = get_from_faststr(&fstr, path).unwrap();
        assert_eq!(out.as_raw_str(), expect);

        // get from traits
        let out = unsafe { get_unchecked(&fstr, path).unwrap() };
        assert_eq!(out.as_raw_str(), expect);
        let out = get(&fstr, path).unwrap();
        assert_eq!(out.as_raw_str(), expect);

        // test for SIMD codes
        let json = json.to_string() + &" ".repeat(1000);
        let out = unsafe { get_unchecked(&json, path).unwrap() };
        assert_eq!(out.as_raw_str(), expect);
        let out = get(&json, path).unwrap();
        assert_eq!(out.as_raw_str(), expect);
    }

    #[test]
    fn test_get_from_empty_path() {
        test_get_ok(r#""""#, &pointer![], r#""""#);
        test_get_ok(r#"{}"#, &pointer![], r#"{}"#);
        test_get_ok(r#"[]"#, &pointer![], r#"[]"#);
        test_get_ok(r#"true"#, &pointer![], r#"true"#);
        test_get_ok(r#"false"#, &pointer![], r#"false"#);
        test_get_ok(r#"null"#, &pointer![], r#"null"#);
    }

    #[test]
    fn test_get_from_json() {
        test_get_ok(
            r#"{"a":"\n\tHello,\nworld!\n"}"#,
            &pointer!["a"],
            r#""\n\tHello,\nworld!\n""#,
        );
        test_get_ok(
            r#"{"a":"\\\\\\\\\\\\\\\\\\\\\\\\\\\\\\"}"#,
            &pointer!["a"],
            r#""\\\\\\\\\\\\\\\\\\\\\\\\\\\\\\""#,
        );
        test_get_ok(
            r#"{"":"\"\\\\\\\\\\\\\\\\\\\\\\\\\\\\\""}"#,
            &pointer![""],
            r#""\"\\\\\\\\\\\\\\\\\\\\\\\\\\\\\"""#,
        );
        test_get_ok("[1, null, 2, 3]", &pointer![], "[1, null, 2, 3]");
        test_get_ok("[[1], [2, 3], [4, 5, 6]]", &pointer![2, 2], "6");
        test_get_ok(
            r#"{"a":{"b":{"c":"hello, world!"}}}"#,
            &pointer!["a", "b", "c"],
            r#""hello, world!""#,
        );
        test_get_ok(
            r#"{"a\"":{"b\"":{"c\"":"hello, world!"}}}"#,
            &pointer!["a\"", "b\"", "c\""],
            r#""hello, world!""#,
        );
    }

    #[test]
    fn test_get_from_json_with_trailings() {
        test_get_ok(
            r#"1230/(xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"#,
            &pointer![],
            r#"1230"#,
        );
    }

    #[test]
    fn test_get_from_json_failed() {
        fn test_get_failed(json: &[u8], path: &JsonPointer) {
            let out = get_from_slice(json, path);
            assert!(out.is_err(), "json is {json:?}");

            // test for SIMD codes
            let json = unsafe { from_utf8_unchecked(json) }.to_string() + &" ".repeat(1000);
            let out = get_from_slice(json.as_bytes(), path);
            assert!(out.is_err());
        }

        test_get_failed(br#"{"a":"\n\tHello,\nworld!\n"}"#, &pointer!["b"]);
        test_get_failed(br#"{"a":"\n\tHello,\nworld!\n"}"#, &pointer!["a", "b"]);
        test_get_failed(br#"{"a":"\n\tHello,\nworld!\n"}"#, &pointer!["a", 1]);
        test_get_failed(br#"{"a": ""invalid", "b":null}"#, &pointer!["a", "b"]);
        test_get_failed(br#"{"a": "", "b":["123]"}"#, &pointer!["a", "b"]);
        let data = [b'"', 0x32, 0x32, 0x32, 0x80, 0x90, b'"'];
        test_get_failed(&data, &pointer![]);
    }

    #[test]
    fn test_get_from_json_with_iter() {
        fn test_str_path(json: &str, path: &[&str], expect: &str) {
            let out = unsafe { get_unchecked(json, path).unwrap() };
            assert_eq!(out.as_raw_str(), expect);
        }

        fn test_faststr_path(json: FastStr, path: &[FastStr], expect: FastStr) {
            let out = unsafe { get_unchecked(&json, path).unwrap() };
            assert_eq!(out.as_raw_str(), expect);
        }

        fn test_index_path(json: &str, path: &[usize], expect: &str) {
            let out = unsafe { get_unchecked(json, path).unwrap() };
            assert_eq!(out.as_raw_str(), expect);
        }
        test_str_path(
            r#"{"a":{"b":{"c":"hello, world!"}}}"#,
            &["a", "b", "c"],
            r#""hello, world!""#,
        );

        test_faststr_path(
            r#"{"a":{"b":{"c":"hello, world!"}}}"#.into(),
            &["a".into(), "b".into(), "c".into()],
            r#""hello, world!""#.into(),
        );

        test_index_path(
            r#"["a", ["b" , ["c", "hello, world!"]]]"#,
            &[1, 1, 1],
            r#""hello, world!""#,
        );
    }

    fn build_tree() -> PointerTree {
        let mut tree = PointerTree::default();
        tree.add_path(["a", "a_b", "a_b_c"].iter()); // 0
        tree.add_path(["a", "a_b"].iter()); // 1
        tree.add_path(pointer!["a", "a_a", 1].iter()); // 2
        tree.add_path(pointer!["a"].iter()); // 3
        tree.add_path(pointer!["a"].iter()); // 4
        tree.add_path(pointer!["b", 2].iter()); // 5
        tree.add_path(pointer![].iter()); // 6
        tree.add_path(pointer!["unknown_key"].iter()); // 7
        assert_eq!(tree.size(), 8);
        tree
    }

    #[test]
    fn test_get_many_after_escaped_key() {
        // A key with a simple escape is unescaped into the key buffer. A later
        // borrowed key must not carry that leftover into the nested lookup.
        let mut tree = PointerTree::new();
        tree.add_path(pointer!["c", "d"].iter());
        tree.add_path(pointer!["e", 0, "f"].iter());
        let json = r#"{"\f":9,"c":{"d":1},"\n":2,"e":[{"f":3}]}"#;

        let many = get_many(json, &tree).unwrap();
        assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "1");
        assert_eq!(many[1].as_ref().unwrap().as_raw_str(), "3");

        let many = unsafe { get_many_unchecked(json, &tree).unwrap() };
        assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "1");
        assert_eq!(many[1].as_ref().unwrap().as_raw_str(), "3");

        // The leftover can also come from the last key of an earlier array element.
        let mut tree = PointerTree::new();
        tree.add_path(pointer!["a", 0, "x"].iter());
        tree.add_path(pointer!["a", 1, "y"].iter());
        let json = r#"{"a":[{"x":1,"\f":2},{"y":3}]}"#;

        let many = get_many(json, &tree).unwrap();
        assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "1");
        assert_eq!(many[1].as_ref().unwrap().as_raw_str(), "3");

        let many = unsafe { get_many_unchecked(json, &tree).unwrap() };
        assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "1");
        assert_eq!(many[1].as_ref().unwrap().as_raw_str(), "3");
    }

    #[test]
    fn test_get_many() {
        let json = Bytes::from(
            r#"{
                "b": [0, 1, true],
                "a": {
                    "a_b":{
                        "a_b_c":"hello, world!"
                    },
                    "a_a": [0, 1, 2]
                }
            }
            "#,
        );

        let tree = build_tree();
        test_many_ok(unsafe { get_many_unchecked(&json, &tree).unwrap() });
        test_many_ok(get_many(&json, &tree).unwrap());

        fn test_many_ok(many: Vec<Option<LazyValue<'_>>>) {
            assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "\"hello, world!\"");
            assert_eq!(
                many[1].as_ref().unwrap().as_raw_str(),
                "{\n                        \"a_b_c\":\"hello, world!\"\n                    }"
            );
            assert_eq!(many[2].as_ref().unwrap().as_raw_str(), "1");
            assert_eq!(many[3].as_ref().unwrap().as_raw_str(), "{\n                    \"a_b\":{\n                        \"a_b_c\":\"hello, world!\"\n                    },\n                    \"a_a\": [0, 1, 2]\n                }");
            assert_eq!(
                many[4].as_ref().unwrap().as_raw_str(),
                many[3].as_ref().unwrap().as_raw_str()
            );
            assert_eq!(many[5].as_ref().unwrap().as_raw_str(), "true");
            // we have strip the leading or trailing spaces
            assert_eq!(many[6].as_ref().unwrap().as_raw_str(), "{\n                \"b\": [0, 1, true],\n                \"a\": {\n                    \"a_b\":{\n                        \"a_b_c\":\"hello, world!\"\n                    },\n                    \"a_a\": [0, 1, 2]\n                }\n            }");
            assert!(many[7].is_none())
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn ignored_nested_arrays(depth: usize) -> String {
        format!(
            r#"{{"ignored":{}0{},"wanted":1}}"#,
            "[".repeat(depth),
            "]".repeat(depth)
        )
    }

    // Verify bounded stack usage: 2 MiB in release builds (unoptimized debug frames are much
    // larger).
    #[cfg(not(target_family = "wasm"))]
    fn with_bounded_stack(f: impl FnOnce() + Send + 'static) {
        let stack_size = if cfg!(debug_assertions) {
            16 * 1024 * 1024
        } else {
            2 * 1024 * 1024
        };
        std::thread::Builder::new()
            .stack_size(stack_size)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    #[cfg(not(target_family = "wasm"))]
    fn test_get_many_recursion_limit() {
        with_bounded_stack(|| {
            // Pointer-tree traversal still recurses, even though skipping does not.
            for depth in [1, 2, 32, 254, 255, 1000] {
                for keys in [false, true] {
                    let mut tree = PointerTree::new();
                    let json = if keys {
                        tree.add_path(vec!["a"; depth]);
                        format!("{}0{}", r#"{"a":"#.repeat(depth), "}".repeat(depth))
                    } else {
                        tree.add_path(vec![0usize; depth]);
                        format!("{}0{}", "[".repeat(depth), "]".repeat(depth))
                    };
                    for checked in [true, false] {
                        let result = if checked {
                            get_many(&json, &tree)
                        } else {
                            unsafe { get_many_unchecked(&json, &tree) }
                        };
                        if depth <= 254 {
                            let many = result.unwrap();
                            assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "0");
                        } else {
                            let err = result.unwrap_err();
                            assert!(matches!(
                                err.error_code(),
                                crate::error::ErrorCode::RecursionLimitExceeded
                            ));
                        }
                    }
                }
            }
        });
    }

    #[test]
    #[cfg(not(target_family = "wasm"))]
    fn test_get_many_skips_deep_unselected_values() {
        let mut tree = PointerTree::new();
        tree.add_path(["wanted"]);
        for depth in [253, 254, 10_000] {
            let json = ignored_nested_arrays(depth);
            let many = get_many(&json, &tree).unwrap();
            assert_eq!(many[0].as_ref().unwrap().as_raw_str(), "1");
        }
    }

    #[test]
    #[cfg(not(target_family = "wasm"))]
    fn test_ignored_fields_keep_iterative_skipping() {
        #[derive(Debug, serde::Deserialize)]
        struct Wanted {
            wanted: u32,
        }
        for depth in [253, 254, 10_000] {
            let value = crate::from_str::<Wanted>(&ignored_nested_arrays(depth)).unwrap();
            assert_eq!(value.wanted, 1);
        }
    }

    #[test]
    fn test_get_with_scratch() {
        let mut scratch = Vec::new();
        let value = get_with_scratch(r#"{"key":1}"#, ["key"], &mut scratch).unwrap();
        assert_eq!(value.as_raw_str(), "1");
        assert_eq!(scratch.capacity(), 0);

        let escaped = r#"{"\u006bey":2}"#;
        let value = get_with_scratch(escaped, ["key"], &mut scratch).unwrap();
        assert_eq!(value.as_raw_str(), "2");
        let capacity = scratch.capacity();
        assert!(capacity >= crate::parser::DEFAULT_KEY_BUF_CAPACITY);
        assert_eq!(
            get_with_scratch(escaped, ["key"], &mut scratch)
                .unwrap()
                .as_raw_str(),
            "2"
        );
        assert_eq!(scratch.capacity(), capacity);
        assert!(get_with_scratch(b"{\"key\":\"\xff\"}".as_slice(), ["key"], &mut scratch).is_err());
    }

    #[test]
    fn test_get_many_into() {
        let mut tree = PointerTree::new();
        tree.add_path(pointer!["child", 0, "value"].iter());
        tree.add_path(["key"]);
        tree.add_path(["missing"]);
        let mut scratch = Vec::new();
        let mut out = [None, None, None];

        let json = r#"{"child":[{"value":7}],"\u006bey":200}"#;
        get_many_into(json, &tree, &mut out, &mut scratch).unwrap();
        let expected = get_many(json, &tree).unwrap();
        for (actual, expected) in out.iter().zip(expected.iter()) {
            assert_eq!(
                actual.as_ref().map(LazyValue::as_raw_str),
                expected.as_ref().map(LazyValue::as_raw_str)
            );
        }
        let capacity = scratch.capacity();
        assert!(capacity >= crate::parser::DEFAULT_KEY_BUF_CAPACITY);
        get_many_into(json, &tree, &mut out, &mut scratch).unwrap();
        assert_eq!(scratch.capacity(), capacity);

        get_many_into(r#"{"child":[{"value":8}]}"#, &tree, &mut out, &mut scratch).unwrap();
        assert_eq!(out[0].as_ref().unwrap().as_raw_str(), "8");
        assert!(out[1].is_none());
        assert!(out[2].is_none());

        assert!(get_many_into(r#"{"child":false}"#, &tree, &mut out, &mut scratch).is_err());
        assert!(out.iter().all(Option::is_none));
        assert!(get_many_into(json, &tree, &mut out[..2], &mut scratch).is_err());

        let mut fresh_scratch = Vec::new();
        get_many_into(
            r#"{"child":[{"value":9}],"key":201}"#,
            &tree,
            &mut out,
            &mut fresh_scratch,
        )
        .unwrap();
        assert_eq!(fresh_scratch.capacity(), 0);
        assert_eq!(out[0].as_ref().unwrap().as_raw_str(), "9");
        assert_eq!(out[1].as_ref().unwrap().as_raw_str(), "201");
        assert!(get_many_into(
            b"{\"child\":[{\"value\":7}],\"key\":\"\xff\"}".as_slice(),
            &tree,
            &mut out,
            &mut scratch
        )
        .is_err());
        assert!(out.iter().all(Option::is_none));
    }

    #[test]
    fn test_get_many_duplicate_key_and_parent_container_completeness() {
        let mut tree = PointerTree::new();
        tree.add_path(["value"]);
        tree.add_path(["value"]);
        tree.add_path(["status"]);
        let json = r#"{"value":1,"value":2,"status":200}"#;

        let many = get_many(json, &tree).unwrap();
        let unchecked = unsafe { get_many_unchecked(json, &tree).unwrap() };
        let mut out = [None, None, None];
        get_many_into(json, &tree, &mut out, &mut Vec::new()).unwrap();
        for values in [&many[..], &unchecked[..], &out[..]] {
            assert_eq!(
                values[0].as_ref().unwrap().as_raw_str(),
                values[1].as_ref().unwrap().as_raw_str()
            );
            assert_eq!(values[2].as_ref().unwrap().as_raw_str(), "200");
        }

        // Duplicate parent key where the second occurrence satisfies the last remaining child slot:
        // must finish reading the parent container before slicing it (never return truncated JSON).
        let mut ptree = PointerTree::new();
        ptree.add_path(["a"]);
        ptree.add_path(["a", "b"]);
        ptree.add_path(["a", "d"]);
        let pjson = r#"{"a":{"b":1,"x":2},"a":{"d":3,"y":4}}"#;
        let res = get_many(pjson, &ptree).unwrap();
        assert_eq!(res[0].as_ref().unwrap().as_raw_str(), r#"{"d":3,"y":4}"#);
        assert_eq!(res[1].as_ref().unwrap().as_raw_str(), "1");
        assert_eq!(res[2].as_ref().unwrap().as_raw_str(), "3");

        // 1. Deeply nested ancestor requiring full container through an intermediate node without
        //    its own output slot.
        let mut deep_tree = PointerTree::new();
        deep_tree.add_path(["a"]);
        deep_tree.add_path(["a", "b", "c"]);
        let deep_json = r#"{"a":{"x":1},"a":{"b":{"c":2,"extra":3},"tail":4}}"#;
        let deep_checked = get_many(deep_json, &deep_tree).unwrap();
        let deep_unchecked = unsafe { get_many_unchecked(deep_json, &deep_tree).unwrap() };
        let mut deep_into = [None, None];
        get_many_into(deep_json, &deep_tree, &mut deep_into, &mut Vec::new()).unwrap();
        for values in [&deep_checked[..], &deep_unchecked[..], &deep_into[..]] {
            assert_eq!(
                values[0].as_ref().unwrap().as_raw_str(),
                r#"{"b":{"c":2,"extra":3},"tail":4}"#
            );
            assert_eq!(values[1].as_ref().unwrap().as_raw_str(), "2");
        }

        // 2. Trailing matched key after remain reaches zero inside a required parent container.
        let mut trail_tree = PointerTree::new();
        trail_tree.add_path(["a"]);
        trail_tree.add_path(["a", "b"]);
        trail_tree.add_path(["a", "d"]);
        let trail_json = r#"{"a":{"b":1},"a":{"d":2,"b":3}}"#;
        let trail_checked = get_many(trail_json, &trail_tree).unwrap();
        let trail_unchecked = unsafe { get_many_unchecked(trail_json, &trail_tree).unwrap() };
        let mut trail_into = [None, None, None];
        get_many_into(trail_json, &trail_tree, &mut trail_into, &mut Vec::new()).unwrap();
        for values in [&trail_checked[..], &trail_unchecked[..], &trail_into[..]] {
            assert_eq!(values[0].as_ref().unwrap().as_raw_str(), r#"{"d":2,"b":3}"#);
            assert_eq!(values[1].as_ref().unwrap().as_raw_str(), "1");
            assert_eq!(values[2].as_ref().unwrap().as_raw_str(), "2");
        }

        // 3. Duplicate key holding arrays where second array completes the last remaining slot
        //    early: must not falsely report GetIndexOutOfArray.
        let mut arr_tree = PointerTree::new();
        arr_tree.add_path(pointer!["a", 0, "x"].iter());
        arr_tree.add_path(pointer!["a", 1].iter());
        let arr_json = r#"{"a":[{"y":0},1],"a":[{"x":2},3]}"#;
        let arr_checked = get_many(arr_json, &arr_tree).unwrap();
        let arr_unchecked = unsafe { get_many_unchecked(arr_json, &arr_tree).unwrap() };
        let mut arr_into = [None, None];
        get_many_into(arr_json, &arr_tree, &mut arr_into, &mut Vec::new()).unwrap();
        for values in [&arr_checked[..], &arr_unchecked[..], &arr_into[..]] {
            assert_eq!(values[0].as_ref().unwrap().as_raw_str(), "2");
            assert_eq!(values[1].as_ref().unwrap().as_raw_str(), "1");
        }

        // 4. Requested array parent with intermediate object and trailing array elements.
        let mut mix_tree = PointerTree::new();
        mix_tree.add_path(["a"]);
        mix_tree.add_path(pointer!["a", 0, "x"].iter());
        let mix_json = r#"{"a":[{"y":0},1],"a":[{"x":2,"z":3},4,5]}"#;
        let mix_checked = get_many(mix_json, &mix_tree).unwrap();
        let mix_unchecked = unsafe { get_many_unchecked(mix_json, &mix_tree).unwrap() };
        let mut mix_into = [None, None];
        get_many_into(mix_json, &mix_tree, &mut mix_into, &mut Vec::new()).unwrap();
        for values in [&mix_checked[..], &mix_unchecked[..], &mix_into[..]] {
            assert_eq!(
                values[0].as_ref().unwrap().as_raw_str(),
                r#"[{"x":2,"z":3},4,5]"#
            );
            assert_eq!(values[1].as_ref().unwrap().as_raw_str(), "2");
        }

        // 5. Shorter duplicate array when the missing index was already resolved by an earlier
        //    occurrence and an unrelated path remains unresolved.
        let mut short_dup_tree = PointerTree::new();
        short_dup_tree.add_path(pointer!["a", 0, "x"].iter());
        short_dup_tree.add_path(pointer!["a", 1].iter());
        short_dup_tree.add_path(["status"]);
        let short_dup_json = r#"{"a":[{"y":0},1],"a":[{"x":2}],"status":200}"#;
        let short_checked = get_many(short_dup_json, &short_dup_tree).unwrap();
        let short_unchecked =
            unsafe { get_many_unchecked(short_dup_json, &short_dup_tree).unwrap() };
        let mut short_into = [None, None, None];
        get_many_into(
            short_dup_json,
            &short_dup_tree,
            &mut short_into,
            &mut Vec::new(),
        )
        .unwrap();
        for values in [&short_checked[..], &short_unchecked[..], &short_into[..]] {
            assert_eq!(values[0].as_ref().unwrap().as_raw_str(), "2");
            assert_eq!(values[1].as_ref().unwrap().as_raw_str(), "1");
            assert_eq!(values[2].as_ref().unwrap().as_raw_str(), "200");
        }
        // Genuine out-of-bounds array still returns GetIndexOutOfArray across all three APIs.
        let oob_json = r#"{"a":[{"x":2}],"status":200}"#;
        assert!(matches!(
            get_many(oob_json, &short_dup_tree)
                .unwrap_err()
                .error_code(),
            crate::error::ErrorCode::GetIndexOutOfArray
        ));
        assert!(matches!(
            unsafe { get_many_unchecked(oob_json, &short_dup_tree) }
                .unwrap_err()
                .error_code(),
            crate::error::ErrorCode::GetIndexOutOfArray
        ));
        let mut oob_into = [None, None, None];
        assert!(matches!(
            get_many_into(oob_json, &short_dup_tree, &mut oob_into, &mut Vec::new())
                .unwrap_err()
                .error_code(),
            crate::error::ErrorCode::GetIndexOutOfArray
        ));
        assert!(oob_into.iter().all(Option::is_none));
    }
}
