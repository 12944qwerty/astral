local t = astral.i18n.t

local NONE = "none"
local MAX_OPTIONS = 63

local KINDS = {
	{ kind = "theme", list = "themes", section = "THEMES", title = "THEME", icon = "res://ic_mana_paint_palette" },
	{ kind = "icon_pack", list = "icon_packs", section = "ICON_PACKS", title = "ICON_PACK", icon = "res://ic_mana_image" },
	{ kind = "emoji_pack", list = "emoji_packs", section = "EMOJI_PACKS", title = "EMOJI_PACK", icon = "res://ic_mana_emoji_slightly_smiling_face" },
	{ kind = "font_pack", list = "font_packs", section = "FONTS", title = "FONT_PACK", icon = "res://ic_mana_letters" },
}

local sections = {}
local applying = false

local function subtitle_of(pack)
	local description = type(pack.description) == "string" and pack.description or ""
	local count = tonumber(pack.count) or 0
	if count > 0 then
		return (t("ICON_COUNT"):gsub("{description}", description):gsub("{count}", tostring(count)))
	end
	return description
end

local function options_for(packs)
	local options = { astral.settings.option(NONE, t("NONE")) }
	for _, pack in ipairs(type(packs) == "table" and packs or {}) do
		if #options > MAX_OPTIONS then
			break
		end
		if type(pack.id) == "string" and pack.id != "" then
			options[#options + 1] = astral.settings.option(pack.id, tostring(pack.name or pack.id), subtitle_of(pack))
		end
	end
	return options
end

local function section_for(entry)
	sections[entry.kind] = sections[entry.kind] or astral.settings.section(t(entry.section))
	return sections[entry.kind]
end

local function refresh()
	local state = astral.client.packs()
	applying = true
	for _, entry in ipairs(KINDS) do
		local active = state.active and state.active[entry.kind] or ""
		local value = active != "" and active or NONE
		section_for(entry):choice(entry.kind, t(entry.title), options_for(state[entry.list]), value)
		astral.settings.set(entry.kind, value)
		if entry.kind == "emoji_pack" then
			sections.emoji_pack:switch("emoji_animated", t("ANIMATED_EMOJI"), state.emoji_animated == true, t("ANIMATED_EMOJI_SUBTITLE"))
			astral.settings.set("emoji_animated", state.emoji_animated == true)
		end
	end
	applying = false
end

refresh()

for _, entry in ipairs(KINDS) do
	astral.settings.on_change(entry.kind, function(value)
		if applying then
			return
		end
		astral.client.select_pack(entry.kind, value == NONE and "" or tostring(value))
	end)
end

astral.settings.on_change("emoji_animated", function(value)
	if not applying then
		astral.client.set_emoji_animated(value == true)
	end
end)

astral.settings.section(t("GET_MORE")):button("import_unbound_theme", t("IMPORT_UNBOUND_THEME"), function()
	astral.client.import_unbound_theme()
end, { subtitle = t("IMPORT_UNBOUND_THEME_SUBTITLE"), icon = "res://ic_mana_download" })

astral.events.on(astral.Event.AddonsChange, refresh)
astral.events.on(astral.Event.AppForeground, refresh)
