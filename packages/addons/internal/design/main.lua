local t = astral.i18n.t

local MAX_OPTIONS = 64

local KINDS = {
	{ kind = "theme", list = "themes", section = "THEMES" },
	{ kind = "icon_pack", list = "icon_packs", section = "ICON_PACKS" },
	{ kind = "emoji_pack", list = "emoji_packs", section = "EMOJI_PACKS" },
	{ kind = "font_pack", list = "font_packs", section = "FONTS" },
}

local sections = {}
local applying = false
local declared_get_more = false

local function subtitle_of(pack)
	local description = type(pack.description) == "string" and pack.description or ""
	local count = tonumber(pack.count) or 0
	if count > 0 then
		return (t("ICON_COUNT"):gsub("{description}", description):gsub("{count}", tostring(count)))
	end
	return description
end

local function options_for(packs)
	local options = {}
	for _, pack in ipairs(type(packs) == "table" and packs or {}) do
		if #options >= MAX_OPTIONS then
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

local function declare_get_more()
	declared_get_more = true
	astral.settings.section(t("GET_MORE")):button("import_unbound_theme", t("IMPORT_UNBOUND_THEME"), function()
		astral.client.import_unbound_theme()
	end, { subtitle = t("IMPORT_UNBOUND_THEME_SUBTITLE"), icon = "res://ic_mana_download" })
end

local function refresh()
	local state = astral.client.packs()
	if #options_for(state.themes) == 0 then
		return
	end
	applying = true
	for _, entry in ipairs(KINDS) do
		local options = options_for(state[entry.list])
		local value = state.active and state.active[entry.kind] or ""
		if #options > 0 then
			section_for(entry):choice(entry.kind, t(entry.section), options, value != "" and value or options[1].value)
			astral.settings.set(entry.kind, value)
		end
		if entry.kind == "emoji_pack" and #options > 0 then
			section_for(entry):switch("emoji_animated", t("ANIMATED_EMOJI"), state.emoji_animated == true, t("ANIMATED_EMOJI_SUBTITLE"))
			astral.settings.set("emoji_animated", state.emoji_animated == true)
		end
	end
	applying = false
	if not declared_get_more then
		declare_get_more()
	end
end

refresh()

for _, entry in ipairs(KINDS) do
	astral.settings.on_change(entry.kind, function(value)
		if applying then
			return
		end
		astral.client.select_pack(entry.kind, tostring(value))
	end)
end

astral.settings.on_change("emoji_animated", function(value)
	if not applying then
		astral.client.set_emoji_animated(value == true)
	end
end)

astral.events.on(astral.Event.AddonsChange, refresh)
astral.events.on(astral.Event.AppForeground, refresh)
