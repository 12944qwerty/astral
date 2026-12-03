local values, patcher, changes, refreshes, sources = {}, nil, {}, 0, {}
local section = {}
function section.choice(_, key, _, choices, default)
	assert(#choices == 4 and choices[1].value == "50")
	values[key] = default
end

astral = {
	i18n = {
		t = |key| -> key,
	},
	settings = {
		values = values,
		section = || -> section,
		option = |value, title| -> { value = value, title = title },
		on_change = function(key, fn)
			changes[key] = fn
		end,
	},
	ui = {
		patch = function(selector, fn)
			sources[#sources + 1] = selector.source
			patcher = fn
		end,
		refresh = function()
			refreshes += 1
		end,
	},
}
dofile(arg[1])

assert(#sources == 3 and sources[1] == "https://media.discordapp.net/stickers/")

assert(patcher({}).size_scale == 0.75)
values.scale = "150"
assert(patcher({}).size_scale == 1.5)
values.scale = "100"
assert(patcher({}) == nil)
values.scale = "nonsense"
assert(patcher({}) == nil)
changes.scale()
assert(refreshes == 1)
print("sticker-sizes ok")
