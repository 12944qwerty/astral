local enums = dofile(arg[1])

for _, name in ipairs({ "base64", "base32", "crypto", "url", "xml", "bigint", "buffer" }) do
	rawset(_G, name, require("pluto:" .. name))
end

local pluto_regex = require("pluto:regex")
local test_regex = {}
test_regex.__index = test_regex

function test_regex.new(source)
	local slashed = source:match("^/.+/%a*$") and source or "/" .. source .. "/"
	return setmetatable({ source = source, compiled = pluto_regex.new(slashed) }, test_regex)
end

function test_regex:match(text)
	return self.compiled:match(text) or nil
end

function test_regex:search(text, offset)
	return self.compiled:search(text, offset)
end

function test_regex:replace(text, replacement)
	return self.compiled:replace(text, replacement)
end

function test_regex:substitute(text, replacement)
	return self.compiled:substitute(text, (replacement:gsub("%$&", "$0")))
end

rawset(_G, "regex", test_regex)

local function with_enums(value)
	if rawget(value, "enums") == nil then
		rawset(value, "enums", enums)
	end
	for name, members in pairs(enums) do
		if rawget(value, name) == nil then
			rawset(value, name, members)
		end
	end
end

local current_astral = {}
with_enums(current_astral)

setmetatable(_G, {
	__index = function(_, key)
		if key == "astral" then
			return current_astral
		end
	end,
	__newindex = function(globals, key, value)
		if key ~= "astral" then
			rawset(globals, key, value)
			return
		end
		if type(value) == "table" then
			with_enums(value)
		end
		current_astral = value
	end,
})

local test = arg[2]
arg = { [0] = test, arg[3], arg[4] }
dofile(test)
