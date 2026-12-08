-- Glue for the bounded string functions in wave_strings/*.rs. A Rust callback
-- can only throw an error object that Lua sees as userdata, so on failure the
-- Rust functions return `false, message` and this shim raises the message as
-- a plain string error at the caller's file:line, as the C library does.
local find, match, gmatch, gsub, rep = ...
local error = error

-- Called as a tail call, so level 2 is the Lua code that called string.*.
local function check(first, ...)
    if first == false then error((...), 2) end
    return first, ...
end

string.find = function(...) return check(find(...)) end
string.match = function(...) return check(match(...)) end
string.gsub = function(...) return check(gsub(...)) end
string.rep = function(...) return check(rep(...)) end
string.gmatch = function(...)
    local step, message = gmatch(...)
    if step == false then error(message, 2) end
    return function() return check(step()) end
end
