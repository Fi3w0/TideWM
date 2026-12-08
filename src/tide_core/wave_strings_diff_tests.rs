//! The Rust pattern functions against the real ones. Every case runs the same
//! Lua snippet in a stock string library and in the sandbox's bounded one, and
//! the results, or the error messages with their locations, must be equal.

use super::wave_lua::new_lua;
use mlua::{Lua, LuaOptions, StdLib};

const SHOW: &str = "local function show(...)
    local t = table.pack(...)
    local out = {}
    for i = 1, t.n do out[i] = type(t[i]) .. ':' .. tostring(t[i]) end
    return table.concat(out, '|')
end
local ok, res = pcall(function()
    local r = table.pack(CALL)
    return show(table.unpack(r, 1, r.n))
end)
return tostring(ok) .. '/' .. res";

/// Collect every iteration of a gmatch call as text.
const WALK: &str = "local ok, res = pcall(function()
    local out = {}
    for a, b, c in CALL do out[#out + 1] = tostring(a) .. ',' .. tostring(b) .. ',' .. tostring(c) end
    return table.concat(out, ';')
end)
return tostring(ok) .. '/' .. tostring(res)";

fn stock_lua() -> Lua {
    Lua::new_with(StdLib::STRING | StdLib::TABLE, LuaOptions::default()).unwrap()
}

fn run(lua: &Lua, template: &str, call: &str) -> String {
    let code = template.replace("CALL", call);
    lua.load(&code)
        .set_name("diff")
        .call::<String>(())
        .unwrap_or_else(|e| format!("outer error: {e}"))
}

/// A Lua string literal that reproduces `bytes` exactly.
fn lit(bytes: &[u8]) -> String {
    let escaped: String = bytes.iter().map(|b| format!("\\{b:03}")).collect();
    format!("\"{escaped}\"")
}

struct Pair {
    stock: Lua,
    bounded: Lua,
    checked: usize,
}

impl Pair {
    fn new() -> Self {
        Self {
            stock: stock_lua(),
            bounded: new_lua().unwrap(),
            checked: 0,
        }
    }

    /// Run `call` through `template` in both states and compare.
    fn same(&mut self, template: &str, call: &str) {
        let (want, got) = (
            run(&self.stock, template, call),
            run(&self.bounded, template, call),
        );
        assert_eq!(got, want, "{call}");
        self.checked += 1;
    }

    fn all(&mut self, subject: &[u8], pattern: &[u8]) {
        let (s, p) = (lit(subject), lit(pattern));
        for extra in [
            "",
            ", 3",
            ", -3",
            ", 100",
            ", 0",
            ", 1, true",
            ", 2, true",
            ", -2, 1",
        ] {
            self.same(SHOW, &format!("string.find({s}, {p}{extra})"));
        }
        for extra in ["", ", 2", ", -2", ", 50"] {
            self.same(SHOW, &format!("string.match({s}, {p}{extra})"));
            self.same(WALK, &format!("string.gmatch({s}, {p}{extra})"));
        }
        for extra in [
            ", 'X'",
            ", '%0%0'",
            ", '<%1>'",
            ", '%1%2'",
            ", '%%'",
            ", '%'",
            ", '%x'",
            ", 7",
            ", 'X', 2",
            ", 'X', 0",
            ", 'X', -1",
            ", {key = 'K', hello = 'H', a = 'A', [1] = 'one', [3] = 'three'}",
            ", {a = true}",
            ", {a = {}}",
            ", function(a, b) return a end",
            ", function(...) return select('#', ...) end",
            ", function(a, b, c) return tostring(a) .. tostring(b) .. tostring(c) end",
            ", function() return false end",
            ", function() return {} end",
            ", true",
            "",
        ] {
            self.same(SHOW, &format!("string.gsub({s}, {p}{extra})"));
        }
    }
}

const SUBJECTS: &[&str] = &[
    "",
    "hello world",
    "  trim me  ",
    "key = value",
    "a.b.c",
    "THE (quick) fox",
    "f(a(b)c)d",
    "x=1, y=22, z=333",
    "aaa",
    "abc123def",
    "one two  three",
    "h\0llo\0",
    "h\u{e9}llo w\u{f6}rld",
    "(foo)(bar)",
    "2026-12-08",
    "abcabc",
    "[tag] a+b",
    "a\nb\tc\r\n",
    "ABC def GHI",
    "aXbXc",
    "]]]",
    "a-b-c",
];

const PATTERNS: &[&str] = &[
    "",
    "hello",
    "o w",
    ".",
    ".-",
    "(.-)",
    "^(.-)%s*$",
    "^%s*(.-)%s*$",
    "(%w+)%s*=%s*(%w+)",
    "^(%w+)%s*=%s*(.*)$",
    "%d+",
    "(%d+)-(%d+)-(%d+)",
    "%b()",
    "%b[]",
    "%bxy",
    "%f[%w]%w+",
    "%f[%W]",
    "%f[%a]",
    "()",
    "(a)(b)(c)",
    "(a*)",
    "a*",
    "a-",
    "a+",
    "a?b",
    "[%a_][%w_]*",
    "[^%s]+",
    "[a-c]+",
    "[%d%-]+",
    "[a-]",
    "[]]",
    "[^]]",
    "[%]]",
    "%u+",
    "%s+$",
    "^$",
    "$",
    "^",
    "^h",
    "^(h)(e)",
    "d$",
    "(%w)%1",
    "(.)%1",
    "%a+()",
    "()%a+()",
    "(%a+) (%a+)",
    "(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)(%a)",
    "[",
    "(",
    ")",
    "%",
    "%b",
    "%f",
    "%fa",
    "[a",
    "(()",
    "%1",
    "(a)%2",
    "%0",
    "x*$",
    "%z",
    "%A+",
    ".-b",
    "e.-o",
    "%.",
    "%%",
    "%l+%u",
    "\0",
    "o\0",
    "%-",
    "-",
    "a-b",
    "[a-c-e]",
    "(a)(",
    "%s*",
    "%w*$",
    "(.-)%s*(%w+)$",
    "^(%S+)%s+(%S+)",
];

#[test]
fn table_of_patterns_and_subjects_matches_stock_lua() {
    let mut pair = Pair::new();
    for subject in SUBJECTS {
        for pattern in PATTERNS {
            pair.all(subject.as_bytes(), pattern.as_bytes());
        }
    }
    assert!(pair.checked > 40_000, "{}", pair.checked);
}

#[test]
fn argument_coercion_and_errors_match_stock_lua() {
    let mut pair = Pair::new();
    for call in [
        "string.find(12345, 34)",
        "string.find('abc', 98)",
        "string.match(1.5, '%d')",
        "string.gsub(123, '2', 'x')",
        "string.gsub('abc', 'b', 2.5)",
        "string.find(nil, 'a')",
        "string.find('a')",
        "string.find('a', {})",
        "string.find('a', 'a', 'x')",
        "string.find('a', 'a', 1.5)",
        "string.find('a', 'a', '1')",
        "string.find('abc', 'b', '2')",
        "string.match('a', 'a', {})",
        "string.gsub('a', 'a')",
        "string.gsub('a', 'a', nil)",
        "string.gsub('a', 'a', 'b', 'x')",
        "string.gsub('a', 'a', 'b', 1.5)",
        "string.gsub('abc', '%w', {a = 1, b = 2.5})",
        "string.gsub('abc', '%w', function(c) return c == 'b' and 7 or nil end)",
        "string.gmatch('a', {})",
        "string.rep('ab', 3)",
        "string.rep('ab', 3, ', ')",
        "string.rep('ab', 0, ', ')",
        "string.rep('ab', -2)",
        "string.rep('', 100, '')",
        "string.rep(12, 2)",
        "string.rep('x', '3')",
        "string.rep('x', 2, 5)",
        "string.rep('x')",
        "string.rep('x', 'many')",
        "string.rep('x', 1.5)",
        "string.rep({}, 2)",
        "string.rep('x', 2, {})",
    ] {
        pair.same(SHOW, call);
    }
}

/// Small deterministic generator, so a failing case can be reproduced.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, bound: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % bound
    }

    fn text(&mut self, alphabet: &[u8], max: usize) -> Vec<u8> {
        let len = self.next(max + 1);
        (0..len)
            .map(|_| alphabet[self.next(alphabet.len())])
            .collect()
    }
}

#[test]
fn random_patterns_match_stock_lua() {
    let mut pair = Pair::new();
    let mut rng = Lcg(0x5eed);
    for _ in 0..1500 {
        let subject = rng.text(b"aab()[] %1.-x", 10);
        let pattern = rng.text(b"aab%.()[]^$*+-?1fwd-x", 8);
        pair.all(&subject, &pattern);
    }
}
