local open
local shown
local handler
astral = {
	log = function() end,
	discord = { permission = {} },
	ButtonStyle = { Primary = "primary" },
	i18n = {
		t = function(key)
			return english[key] or key
		end,
	},
	settings = {
		button = function(_, _, fn)
			open = fn
		end,
	},
	ui = {
		build = {
			text = |text| -> { text = text },
			buttons = |entries| -> { buttons = entries },
		},
		sheet = function(spec, fn)
			shown, handler = spec, fn
			return 1
		end,
		sheet_update = function(_, spec)
			shown = spec
		end,
		sheet_close = function() end,
	},
}
dofile(arg[2])
dofile(arg[1])

open()
assert(shown.items[1].text == english.COUNT:format(0), "starts at zero")
handler("add", "")
handler("add", "")
assert(shown.items[1].text == english.COUNT:format(2), "add counts up")
handler("reset", "")
assert(shown.items[1].text == english.COUNT:format(0), "reset goes back to zero")
print("SLUG ok")
