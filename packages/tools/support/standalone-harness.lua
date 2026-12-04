local native, enum_source, folder, test, main, prelude_source = ...

local PRELUDE = "astral:prelude"
local enums = load("return " .. enum_source, "=enums")()
local system_dofile = dofile

local function run_file(path, ...)
	local chunk, problem = loadfile(path)
	if not chunk then
		error(problem, 2)
	end
	return chunk(...)
end

dofile = function(path)
	if path == PRELUDE then
		return load(prelude_source, "=prelude")()
	end
	return system_dofile(path)
end

local function reader(text)
	local position = 1
	local handle = {}

	local function next_line()
		if position > #text then
			return nil
		end
		local stop = text:find("\n", position, true)
		local line = text:sub(position, (stop or #text + 1) - 1)
		position = (stop or #text) + 1
		return line
	end

	function handle:lines()
		return next_line
	end

	function handle:read(format)
		local wanted = tostring(format or "l"):gsub("^%*", "")
		if wanted == "a" then
			local rest = text:sub(position)
			position = #text + 1
			return rest
		end
		return next_line()
	end

	function handle:close()
		return true
	end

	return handle
end

io = {
	open = function(path, mode)
		if mode and mode:find("[wa+]") then
			return nil, "astral-dev tests cannot write files"
		end
		local text, problem = native.read(path)
		if not text then
			return nil, problem
		end
		return reader(text)
	end,
}

os = { time = native.time, clock = native.clock, date = native.date }

local loaded = {}
package = { path = "", loaded = loaded }
require = function(name)
	if loaded[name] ~= nil then
		return loaded[name]
	end
	local library = name:match("^pluto:(.+)$")
	local value
	if library then
		value = rawget(_G, library)
		if value == nil then
			error("pluto:" .. library .. " is not available to astral plugins", 2)
		end
	else
		value = run_file(folder .. "/" .. name:gsub("%.", "/") .. ".lua", name)
	end
	if value == nil then
		value = true
	end
	loaded[name] = value
	return value
end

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

arg = { [0] = test, main, PRELUDE }
dofile(test)
