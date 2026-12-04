local patch
local presses = {}
local now = 0
local scheduled = {}
astral = {
	log = function() end,
	time = {
		now_ms = function()
			return now
		end,
		after = function(_, fn)
			scheduled[#scheduled + 1] = fn
		end,
	},
	ui = {
		patch = function(selector, fn)
			assert(selector.id == "masked-link-trust", "patches the trust checkbox")
			patch = fn
		end,
		press = function(identifier, options)
			presses[#presses + 1] = { identifier = identifier, after = options.after }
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

assert(patch({ id = "masked-link-trust" }) == nil, "the checkbox keeps its look")
run_scheduled()
assert(#presses == 1 and presses[1].identifier == "masked-link-trust" and presses[1].after == 1, "presses Visit Site, the control after the checkbox")

patch({ id = "masked-link-trust" })
run_scheduled()
assert(#presses == 1, "redraws of the same dialog press once")

now = 2000
patch({ id = "masked-link-trust" })
run_scheduled()
assert(#presses == 2, "the next dialog is confirmed too")
print("always-trust ok")
