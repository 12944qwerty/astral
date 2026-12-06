local declared, changes, values, events, buttons = {}, {}, {}, {}, {}
local selected, animated, imported
local state = {
	themes = {},
	icon_packs = { { id = "pastel", name = "Pastel", description = "Soft", count = 12 } },
	emoji_packs = { { id = "fluent", name = "Fluent" } },
	font_packs = {},
	active = { theme = "midnight", icon_pack = "", emoji_pack = "", font_pack = "" },
	emoji_animated = true,
}
local section = {}
function section:choice(key, title, options, default)
	declared[key] = { title = title, options = options, default = default }
	return default
end
function section:switch(key, _, default)
	declared[key] = { default = default }
	return default
end
function section:button(key, _, fn)
	buttons[key] = fn
end
astral = {
	Event = { AddonsChange = "addons.change", AppForeground = "app.foreground" },
	i18n = { t = |key| -> key == "ICON_COUNT" and "{description} · {count} icons" or key },
	settings = {
		section = || -> setmetatable({}, { __index = section }),
		option = |value, title, subtitle| -> { value = value, title = title, subtitle = subtitle },
		set = function(key, value)
			values[key] = value
			if changes[key] then
				changes[key](value)
			end
		end,
		on_change = function(key, fn)
			changes[key] = fn
		end,
	},
	client = {
		packs = || -> state,
		select_pack = function(kind, id)
			selected = { kind = kind, id = id }
			return true
		end,
		set_emoji_animated = function(on)
			animated = on
		end,
		import_unbound_theme = function()
			imported = true
		end,
	},
	events = {
		on = function(event, fn)
			events[event] = fn
		end,
	},
}
dofile(arg[1])
assert(next(declared) == nil and next(buttons) == nil)
state.themes = { { id = "midnight", name = "Midnight" } }
events["app.foreground"]()
assert(declared.theme.default == "midnight" and #declared.theme.options == 1 and declared.theme.title == "THEMES")
assert(declared.icon_pack.default == "pastel")
assert(declared.icon_pack.options[1].subtitle == "Soft · 12 icons")
assert(declared.font_pack == nil)
assert(declared.emoji_animated.default == true)
assert(selected == nil)
changes.icon_pack("pastel")
assert(selected.kind == "icon_pack" and selected.id == "pastel")
changes.theme("midnight")
assert(selected.kind == "theme" and selected.id == "midnight")
changes.emoji_animated(false)
assert(animated == false)
buttons.import_unbound_theme()
assert(imported)
state.font_packs = { { id = "inter", name = "Inter" } }
selected = nil
events["addons.change"]()
assert(#declared.font_pack.options == 1 and selected == nil)
assert(events["app.foreground"])
