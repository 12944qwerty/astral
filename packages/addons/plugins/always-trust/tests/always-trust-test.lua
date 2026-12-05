local patches = {}
local presses = {}
local values = {}
local now = 0
local scheduled = {}
astral = {
	log = function() end,
	i18n = { t = |key| -> key },
	settings = {
		switch = function() end,
		get = function(key, fallback)
			if values[key] == nil then
				return fallback
			end
			return values[key]
		end,
	},
	time = {
		now_ms = || -> now,
		after = function(_, fn)
			scheduled[#scheduled + 1] = fn
		end,
	},
	ui = {
		patch = function(selector, fn)
			patches[selector.id] = fn
		end,
		press = function(identifier, options)
			presses[#presses + 1] = { identifier = identifier, after = options and options.after }
			return true
		end,
	},
}
dofile(arg[1])

local function run_scheduled()
	for _, fn in ipairs(scheduled) do
		fn()
	end
	scheduled = {}
end

local link = patches["masked-link-trust"]
local download = patches["suspicious-download-continue"]
assert(link({}) == nil, "the checkbox keeps its look")
run_scheduled()
assert(#presses == 1 and presses[1].identifier == "masked-link-trust" and presses[1].after == 1, "presses Visit Site, the control after the checkbox")

link({})
run_scheduled()
assert(#presses == 1, "redraws of the same dialog press once")

now = 2000
link({})
run_scheduled()
assert(#presses == 2, "the next dialog is confirmed too")

download({})
run_scheduled()
assert(#presses == 3 and presses[3].identifier == "suspicious-download-continue" and presses[3].after == nil, "downloads continue past the warning")

now = 4000
values.file = false
download({})
run_scheduled()
assert(#presses == 3, "the download switch keeps the warning")
values.domain = false
link({})
run_scheduled()
assert(#presses == 3, "the link switch keeps the question")
print("always-trust ok")
