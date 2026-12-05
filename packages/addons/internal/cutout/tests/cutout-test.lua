local shown = {}
local listener

astral = {
	i18n = { t = |key| -> key },
	client = { set_cutout = |visible| -> table.insert(shown, visible) },
	settings = {
		switch = |_, _, default| -> default,
		on_change = function(key, fn)
			assert(key == "show")
			listener = fn
		end,
	},
}

dofile(arg[1])

assert(shown[1] == true, "shows the logo by default")
listener(false)
assert(shown[2] == false, "the switch hides it")
print("cutout ok")
