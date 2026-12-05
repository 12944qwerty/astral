local t = astral.i18n.t

local DISCORD = "discord"
local ICON_PREFIX = "Astral"
local ICON_SUFFIX = "Icon"

local function icon_title(name)
	local variant = name
	if variant:sub(1, #ICON_PREFIX) == ICON_PREFIX then
		variant = variant:sub(#ICON_PREFIX + 1)
	end
	if variant:sub(-#ICON_SUFFIX) == ICON_SUFFIX then
		variant = variant:sub(1, -#ICON_SUFFIX - 1)
	end
	return variant == "" and "astral" or $"astral {variant}"
end

local function declare_unsupported()
	astral.settings.button("unsupported", t("UNSUPPORTED"), function() end, { subtitle = t("UNSUPPORTED_SUBTITLE") })
end

local function declare_icons(state)
	local options = { astral.settings.option(DISCORD, "Discord") }
	for state.icons as name do
		table.insert(options, astral.settings.option(name, icon_title(name)))
	end
	astral.settings.choice("icon", t("APP_ICON"), options, DISCORD, { subtitle = t("APP_ICON_SUBTITLE") })
	astral.settings.set("icon", state.current == "" and DISCORD or state.current)
	astral.settings.on_change("icon", function(value)
		local name = tostring(value)
		astral.client.set_app_icon(name == DISCORD and "" or name)
	end)
end

local state = astral.client.app_icons()
if state.supported and #state.icons > 0 then
	declare_icons(state)
else
	declare_unsupported()
end
