-- Bounded string functions for the Wave sandbox. The instruction hook that
-- limits config execution cannot run inside C, so one string.find with a
-- backtracking pattern would hold the compositor thread for minutes. Each
-- wrapper estimates the worst-case matching work first and raises an
-- ordinary Lua error (reported with the caller's file:line) when the call
-- is out of bounds. The limits come from wave_strings.rs.
local MAX_SUBJECT, MAX_PATTERN, MAX_WORK, MAX_REP = ...

local type, tostring, tonumber, error, select = type, tostring, tonumber, error, select
local byte = string.byte
local raw_find, raw_match, raw_gmatch, raw_gsub, raw_rep =
    string.find, string.match, string.gmatch, string.gsub, string.rep

-- Byte length of a string or number argument, nil for any other type.
local function text_length(value)
    local kind = type(value)
    if kind == "string" then return #value end
    if kind == "number" then return #tostring(value) end
    return nil
end

-- Length of a pattern function's string argument, with lstrlib's own
-- message for a wrong type. Checking here keeps the error at the caller's
-- file:line instead of inside these wrappers.
local function length(name, index, value)
    local size = text_length(value)
    if size then return size end
    error("bad argument #" .. index .. " to '" .. name .. "' (string expected, got " .. type(value) .. ")", 4)
end

-- Counts the pattern items that can backtrack: the repeats `*`, `+`, `-`
-- and `?`, plus `%b`, which rescans to its closing character at every start.
-- The parse follows lstrlib's do_match: only a single character, a `%` class
-- or a `[set]` takes a repeat, so the `-` in `(%d+)-(%d+)` is a literal. It
-- may count a few items too many (a `*` after `%f[set]` is a literal), never
-- too few.
local function backtracking_items(pattern, index)
    local count, last = 0, #pattern
    while index <= last do
        local c = byte(pattern, index)
        local stop = index + 1
        local repeatable = true
        if c == 40 or c == 41 then -- ( or ): captures take no repeat
            repeatable = false
        elseif c == 37 then -- %
            local escaped = byte(pattern, stop)
            if escaped == 98 then -- %bxy
                count = count + 1
                stop = index + 4
                repeatable = false
            else
                stop = index + 2
                -- a back reference %1 to %9 takes no repeat either
                repeatable = not (escaped and escaped >= 49 and escaped <= 57)
            end
        elseif c == 91 then -- [set]; its first character is never the end
            if byte(pattern, stop) == 94 then stop = stop + 1 end
            repeat
                local inner = byte(pattern, stop)
                stop = stop + 1
                if inner == 37 then stop = stop + 1 end
            until stop > last or byte(pattern, stop) == 93
            stop = stop + 1
        end
        if repeatable then
            local repeat_char = byte(pattern, stop)
            if repeat_char == 42 or repeat_char == 43 or repeat_char == 45 or repeat_char == 63 then
                count = count + 1
                stop = stop + 1
            end
        end
        index = stop
    end
    return count
end

-- The matcher tries every start position unless the pattern is anchored, and
-- each repeat can retry the rest of the pattern once per way of splitting
-- the subject, so the worst case is the number of ways to place the start
-- and the repeats: C(length + e, e) with e = repeats (+ 1 if unanchored).
local function worst_case_work(length, e)
    local work = 1
    for i = 1, e do
        work = work * (length + i) / i
        if work > MAX_WORK then break end
    end
    return work
end

local function guard(name, subject, pattern, anchorable, plain)
    local subject_len, pattern_len = length(name, 1, subject), length(name, 2, pattern)
    name = "string." .. name
    if subject_len > MAX_SUBJECT then
        error(name .. ": string too long (" .. subject_len .. " bytes, limit " .. MAX_SUBJECT .. ")", 3)
    end
    if pattern_len > MAX_PATTERN then
        error(name .. ": pattern too long (" .. pattern_len .. " bytes, limit " .. MAX_PATTERN .. ")", 3)
    end
    if pattern_len == 0 then return end
    local exponent, first = 1, 1
    if not plain then
        pattern = tostring(pattern)
        if anchorable and byte(pattern, 1) == 94 then
            exponent, first = 0, 2
        end
        exponent = exponent + backtracking_items(pattern, first)
    end
    if worst_case_work(subject_len, exponent) > MAX_WORK then
        error(name .. ": pattern too complex for a " .. subject_len .. "-byte string; "
            .. "anchor it with ^, use fewer *, +, - and ? repeats, or match a shorter string", 3)
    end
end

string.find = function(subject, pattern, ...)
    guard("find", subject, pattern, true, (select(2, ...)))
    return raw_find(subject, pattern, ...)
end
string.match = function(subject, pattern, ...)
    guard("match", subject, pattern, true, false)
    return raw_match(subject, pattern, ...)
end
-- gmatch treats a leading ^ as a literal, so it is never anchored.
string.gmatch = function(subject, pattern, ...)
    guard("gmatch", subject, pattern, false, false)
    return raw_gmatch(subject, pattern, ...)
end
string.gsub = function(subject, pattern, ...)
    guard("gsub", subject, pattern, true, false)
    local replacement = (...)
    local kind = type(replacement)
    if kind ~= "string" and kind ~= "number" and kind ~= "table" and kind ~= "function" then
        error("bad argument #3 to 'gsub' (string/function/table expected, got " .. kind .. ")", 2)
    end
    return raw_gsub(subject, pattern, ...)
end

-- Lua 5.4 spends one loop iteration per repeat even when the string is
-- empty, so string.rep("", 2^31) takes seconds without allocating anything.
string.rep = function(subject, count, separator)
    local times = tonumber(count)
    local unit = text_length(subject)
    local gap = separator == nil and 0 or text_length(separator)
    if times and times > 0 and unit and gap then
        if unit + gap == 0 then return "" end
        if times * unit + (times - 1) * gap > MAX_REP then
            error("string.rep: string too long (limit " .. MAX_REP .. " bytes)", 2)
        end
    end
    return raw_rep(subject, count, separator)
end
