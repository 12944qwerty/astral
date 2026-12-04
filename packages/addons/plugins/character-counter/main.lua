local t = astral.i18n.t

local STANDARD_LIMIT, NITRO_LIMIT = 2000, 4000
local NITRO = 2
local COUNTER_HEIGHT = 20
local COUNTER_RIGHT = 12
local COUNTER_LIFT = -26
local SURFACE = 0x1FFFFFFF
local REFRESH_MS = 80
local EMPTY_CHECK_MS = 500
local TONES = {
	primary = 0xFF5865F2,
	muted = 0xFFF2F3F5,
	yellow = 0xFFFEE75C,
	orange = 0xFFF0B232,
	red = 0xFFED4245,
}

local appearance = astral.settings.section(t("APPEARANCE"))
appearance:switch("colorEffects", t("COLOR_THRESHOLDS"), true, t("COLOR_THRESHOLDS_SUBTITLE"))

local function cached_premium_type()
	local me = astral.discord.me and astral.discord.me()
	local user = me and astral.discord.user(me)
	return user and tonumber(user.premium_type) or 0
end

local premium_type = cached_premium_type()
local length = 0
local refresh_pending = false

local function utf16_length(text)
	local ok, count = pcall(function()
		local units = 0
		for _, code in utf8.codes(text) do
			units += (code > 0xFFFF and 2 or 1)
		end
		return units
	end)
	return ok and count or #text
end

local function character_limit()
	return premium_type == NITRO and NITRO_LIMIT or STANDARD_LIMIT
end

local function tone(used, limit)
	if astral.settings.values.colorEffects == false then
		return TONES.primary
	end
	local share = used / limit
	if share < 0.5 then
		return TONES.muted
	elseif share < 0.75 then
		return TONES.yellow
	elseif share < 0.9 then
		return TONES.orange
	end
	return TONES.red
end

local function refresh_soon()
	if refresh_pending then
		return
	end
	refresh_pending = true
	astral.time.after(REFRESH_MS, function()
		refresh_pending = false
		astral.ui.refresh()
	end)
end

local watching = false

local function watch_for_empty()
	if watching then
		return
	end
	watching = true
	astral.time.after(EMPTY_CHECK_MS, function()
		watching = false
		if length == 0 then
			return
		end
		if astral.ui.composer_text() == "" then
			length = 0
			astral.ui.refresh()
		else
			watch_for_empty()
		end
	end)
end

astral.ui.composer(function(text)
	local counted = utf16_length(text)
	if counted != length then
		length = counted
		refresh_soon()
	end
	if length > 0 then
		watch_for_empty()
	end
	return {}
end)

astral.ui.insert({ id = "composer-controls-frame", path = "^^" }, function()
	if length == 0 then
		return nil
	end
	local limit = character_limit()
	return {
		type = astral.InsertNodeType.View,
		absolute = true,
		fill = true,
		row = true,
		justify = astral.Justify.End,
		margin = { 0, COUNTER_LIFT, 0, 0 },
		padding = { 0, 0, COUNTER_RIGHT, 0 },
		children = {
			{
				type = astral.InsertNodeType.View,
				row = true,
				align = astral.Align.Center,
				justify = astral.Justify.Center,
				height = COUNTER_HEIGHT,
				radius = COUNTER_HEIGHT / 2,
				background = SURFACE,
				padding = { 7, 0, 7, 0 },
				fixed = true,
				label = t("COUNTER_LABEL", { length = length, limit = limit }),
				children = {
					{
						type = astral.InsertNodeType.Text,
						text = string.format("%d/%d", length, limit),
						size = 11,
						weight = 600,
						color = tone(length, limit),
						fixed = true,
					},
				},
			},
		},
	}
end)

astral.events.on(astral.Event.Gateway, function(event)
	local user = type(event.data) == "table" and event.data.user
	if type(user) == "table" then
		premium_type = tonumber(user.premium_type) or 0
		astral.ui.refresh()
	end
	return nil
end, { "READY" })

astral.settings.on_change("colorEffects", function()
	astral.ui.refresh()
end)
