set -eu
D=$PWD
cp -R "$D/base/." "$D/ir/"
cat >>"$D/ir/src/parser.rs" <<'RS'

#[no_mangle]
pub fn probe_skip(x:u32)->bool {
    let [a,b,c,d]=x.to_le_bytes();
    let s=[b'u',a,b,c,d,b'"'];
    let mut p=Parser::new(crate::reader::Read::new(&s,false));
    p.skip_escaped_chars().is_ok() && p.read.index()==5
}
#[no_mangle]
pub fn probe_zero(sign:bool)->u64 {
    match sonic_number::parse_number(b"0", &mut 0, sign).unwrap() {
        sonic_number::ParserNumber::Unsigned(n) => (n as f64).to_bits(),
        sonic_number::ParserNumber::Float(x) => x.to_bits(),
        _=>unreachable!()
    }
}
RS
python3 - <<'PY'
from pathlib import Path
for path,fn in [('parser.rs','    fn skip_escaped_chars('),('reader.rs','    pub(crate) fn new_in(')]:
 p=Path.cwd()/'ir/src'/path
 s=p.read_text()
 assert s.count(fn)==1
 s=s.replace('    #[inline]\n'+fn,fn).replace(fn,'    #[inline(always)]\n'+fn)
 p.write_text(s)
PY
export CARGO_TARGET_DIR="$D/target"
cargo rustc --manifest-path "$D/ir/Cargo.toml" --lib --release -- --emit=llvm-ir
sed -n '/^define .*@probe_/,/^}/p' "$D"/target/release/deps/sonic_rs-*.ll >probes.ll
