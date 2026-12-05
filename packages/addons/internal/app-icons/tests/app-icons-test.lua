local declared, listener, chosen, stored

astral = {
	i18n = { t = |key| -> key },
	client = {
		app_icons = || -> { supported = true, current = "AstralMidnightIcon", icons = { "AstralIcon", "AstralMidnightIcon" } },
		set_app_icon = function(name)
			chosen = name
			return true
		end,
	},
	settings = {
		option = |value, title| -> { value = value, title = title },
		choice = function(key, _, options, default)
			declared = { key = key, options = options, default = default }
			return default
		end,
		set = function(_, value)
			stored = value
		end,
		on_change = function(_, fn)
			listener = fn
		end,
		button = function() end,
	},
}

dofile(arg[1])

assert(declared.key == "icon" and #declared.options == 3, "offers Discord and both astral icons")
assert(declared.options[2].title == "astral" and declared.options[3].title == "astral Midnight", "names the icons")
assert(stored == "AstralMidnightIcon", "reflects the icon in use")
listener("discord")
assert(chosen == "", "Discord resets to the primary icon")
listener("AstralIcon")
assert(chosen == "AstralIcon", "applies the chosen icon")
print("app-icons ok")
