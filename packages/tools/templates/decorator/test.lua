local decorator
astral = {
	log = function() end,
	i18n = {
		t = function(key)
			return english[key] or key
		end,
	},
	settings = {
		switch = function(_, _, default)
			return default
		end,
		choice = function(_, _, _, default)
			return default
		end,
	},
	ui = {
		decorate = function(_, fn)
			decorator = fn
		end,
		relabel = function() end,
	},
	discord = { permission = {} },
}
dofile(arg[2])
dofile(arg[1])

local pills = decorator({ user_id = "1" })
assert(#pills == 1 and pills[1].text == english.PILL, "one pill for an author")
astral.on_setting("showPill", false)
assert(decorator({ user_id = "1" }) == nil, "no pill when switched off")
print("SLUG ok")
