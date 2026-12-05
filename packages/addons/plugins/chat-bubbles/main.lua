local t = astral.i18n.t

local AUTOMATIC = 0xFF000000
local MENTION = "#F0B232"

local BLUR_RADIUS = { off = 0, light = 6, medium = 14, strong = 28 }

local MESSAGES = {
	layout = "dynamic",
	radius = 16,
	horizontalPadding = 14,
	verticalPadding = 10,
	spacing = 6,
	opacity = 100,
	mediaCorners = "none",
	cornerCurve = "continuous",
	grouping = astral.BubbleGrouping.Grouped,
	roundOuter = true,
	groupSpacing = 4,
	roomyRows = true,
	color = "",
	ownColor = "",
}

local function with_grouping(grouping)
	local look = {}
	for key, value in MESSAGES do
		look[key] = value
	end
	look.grouping = grouping
	return look
end

local PRESETS = {
	messages = MESSAGES,
	rounded = with_grouping(astral.BubbleGrouping.Separate),
	joined = with_grouping(astral.BubbleGrouping.Joined),
}

local presets = astral.settings.section(t("PRESETS"))
presets:choice("preset", t("PRESETS"), {
	astral.settings.option("messages", t("PRESET_MESSAGES"), t("PRESET_MESSAGES_SUBTITLE")),
	astral.settings.option("rounded", t("PRESET_ROUNDED"), t("PRESET_ROUNDED_SUBTITLE")),
	astral.settings.option("joined", t("PRESET_JOINED"), t("PRESET_JOINED_SUBTITLE")),
}, "messages", t("PRESETS_DESCRIPTION"))

local style = astral.settings.section(t("LAYOUT"))
style:choice("layout", t("LAYOUT"), {
	astral.settings.option("dynamic", t("LAYOUT_FIT"), t("LAYOUT_FIT_SUBTITLE")),
	astral.settings.option("card", t("LAYOUT_CARD"), t("LAYOUT_CARD_SUBTITLE")),
}, "dynamic")

local colors = astral.settings.section(t("COLORS"))
colors:color("color", t("BUBBLE_COLOR"), "")
colors:color("ownColor", t("OWN_COLOR"), "", t("OWN_COLOR_FALLBACK"))
colors:number("opacity", t("OPACITY"), { min = 5, max = 100, step = 5, default = 100 })
colors:choice("blur", t("BLUR"), {
	astral.settings.option("off", t("BLUR_OFF")),
	astral.settings.option("light", t("BLUR_LIGHT")),
	astral.settings.option("medium", t("BLUR_MEDIUM")),
	astral.settings.option("strong", t("BLUR_STRONG")),
}, "off", t("BLUR_SUBTITLE"))

local mentions = astral.settings.section(t("MENTIONS"))
mentions:color("mentionColor", t("MENTION_COLOR"), MENTION, t("MENTION_COLOR_FALLBACK"))
mentions:number("mentionTint", t("MENTION_TINT"), { min = 0, max = 60, step = 2, default = 12 })
mentions:number("mentionWidth", t("MENTION_WIDTH"), { min = 0, max = 3, step = 0.25, default = 0.5 })
mentions:number("mentionOpacity", t("MENTION_OPACITY"), { min = 0, max = 100, step = 5, default = 40 })

local shape = astral.settings.section(t("SHAPE"))
shape:number("radius", t("CORNER_RADIUS"), { min = 0, max = 32, step = 1, default = 16 })
shape:choice("cornerCurve", t("CORNER_CURVE"), {
	astral.settings.option("continuous", t("CURVE_CONTINUOUS")),
	astral.settings.option("circular", t("CURVE_CIRCULAR")),
}, "continuous")
shape:choice("mediaCorners", t("MEDIA_CORNERS"), {
	astral.settings.option("none", t("MEDIA_NONE"), t("MEDIA_NONE_SUBTITLE")),
	astral.settings.option("concentric", t("MEDIA_CONCENTRIC"), t("MEDIA_CONCENTRIC_SUBTITLE")),
	astral.settings.option("flush", t("MEDIA_FLUSH"), t("MEDIA_FLUSH_SUBTITLE")),
	astral.settings.option("reround", t("MEDIA_REROUND"), t("MEDIA_REROUND_SUBTITLE")),
}, "none")

local spacing = astral.settings.section(t("SPACING_SECTION"))
spacing:number("horizontalPadding", t("HORIZONTAL_PADDING"), { min = 4, max = 24, step = 1, default = 14 })
spacing:number("verticalPadding", t("VERTICAL_PADDING"), { min = 2, max = 20, step = 1, default = 10 })
spacing:number("spacing", t("SPACING"), { min = 0, max = 16, step = 1, default = 6 })
spacing:number("groupSpacing", t("GROUP_SPACING"), { min = 0, max = 16, step = 1, default = 4 })
spacing:switch("roomyRows", t("ROOMY_ROWS"), true, { subtitle = t("ROOMY_ROWS_SUBTITLE") })

local groups = astral.settings.section(t("GROUPS"))
groups:choice("grouping", t("GROUPING"), {
	astral.settings.option(astral.BubbleGrouping.Grouped, t("GROUPING_GROUPED")),
	astral.settings.option(astral.BubbleGrouping.Separate, t("GROUPING_SEPARATE")),
	astral.settings.option(astral.BubbleGrouping.Joined, t("GROUPING_JOINED")),
}, astral.BubbleGrouping.Grouped, t("GROUPING_SUBTITLE"))
groups:switch("roundOuter", t("ROUND_OUTER"), true, { subtitle = t("ROUND_OUTER_SUBTITLE") })

local layout = astral.settings.section(t("NAME_AVATAR"))
layout:choice("name", t("NAME_INSIDE"), {
	astral.settings.option(astral.NamePlacement.Inside, t("NAME_INSIDE"), t("NAME_INSIDE_SUBTITLE")),
	astral.settings.option(astral.NamePlacement.Above, t("NAME_ABOVE"), t("NAME_ABOVE_SUBTITLE")),
}, astral.NamePlacement.Inside)
layout:choice("time", t("TIME"), {
	astral.settings.option(astral.TimePlacement.Header, t("TIME_HEADER"), t("TIME_HEADER_SUBTITLE")),
	astral.settings.option(astral.TimePlacement.Inline, t("TIME_INLINE"), t("TIME_INLINE_SUBTITLE")),
	astral.settings.option(astral.TimePlacement.Hidden, t("TIME_HIDDEN"), t("TIME_HIDDEN_SUBTITLE")),
}, astral.TimePlacement.Header)
layout:choice("reply", t("REPLY"), {
	astral.settings.option(astral.ReplyPlacement.Inside, t("REPLY_QUOTE")),
	astral.settings.option(astral.ReplyPlacement.Above, t("REPLY_ICON")),
	astral.settings.option(astral.ReplyPlacement.Bubble, t("REPLY_BUBBLE")),
}, astral.ReplyPlacement.Inside, t("REPLY_SUBTITLE"))

local function same(value, expected)
	if type(expected) == "string" then
		return string.lower(tostring(value or "")) == string.lower(expected)
	end
	return value == expected
end

local function matching_preset()
	for _, name in ipairs({ "messages", "rounded", "joined" }) do
		local matches = true
		for key, expected in PRESETS[name] do
			if not same(astral.settings.get(key, MESSAGES[key]), expected) then
				matches = false
				break
			end
		end
		if matches then
			return name
		end
	end
	return nil
end

local applying = false

local function show_matching_preset()
	applying = true
	astral.settings.set("preset", matching_preset() or "")
	applying = false
end

local function apply_preset(name)
	applying = true
	for key, value in PRESETS[name] do
		astral.settings.set(key, value)
	end
	astral.settings.set("preset", name)
	applying = false
end

astral.settings.on_change("preset", function(name)
	if applying or not PRESETS[name] then
		return
	end
	if matching_preset() != nil then
		apply_preset(name)
		return
	end
	astral.ui.confirm({
		title = t("PRESET_REPLACE"),
		message = t("PRESET_REPLACE_BODY"),
		confirm = t("PRESET_REPLACE_CONFIRM"),
	}, function(accepted)
		if accepted then
			apply_preset(name)
		else
			show_matching_preset()
		end
	end)
end)

for key in pairs(MESSAGES) do
	astral.settings.on_change(key, function()
		if not applying then
			show_matching_preset()
		end
	end)
end

local function picked(value)
	return value != nil and value != ""
end

local function with_opacity(color, values)
	local alpha = math.floor((values.opacity or 100) * 255 / 100 + 0.5)
	return astral.Color.from(color):with_alpha(alpha)
end

local function mentions_me(message)
	if type(message) != "table" then
		return false
	end
	if message.mention_everyone == true then
		return true
	end
	local me = astral.discord.me()
	for _, user in ipairs(type(message.mentions) == "table" and message.mentions or {}) do
		if type(user) == "table" and user.id == me then
			return true
		end
	end
	return false
end

local function tinted(base, values)
	local tint = (values.mentionTint or 12) / 100
	local mr, mg, mb = astral.Color.from(values.mentionColor or MENTION):channels()
	local br, bg, bb, ba = astral.Color.from(base):channels()
	local function mix(from, to)
		return math.floor(from + (to - from) * tint + 0.5)
	end
	return astral.Color.rgb(mix(br, mr), mix(bg, mg), mix(bb, mb), math.max(ba, math.floor(255 * tint + 0.5)))
end

local function mentioned(node, own)
	local message = not own and node.message_id and node.channel_id and astral.discord.message(node.channel_id, node.message_id)
	return message and mentions_me(message)
end

local function bubble_color(node, values)
	local own = picked(values.ownColor) and node.author_id != nil and node.author_id == astral.discord.me()
	local base = own and with_opacity(values.ownColor, values)
		or (picked(values.color) and with_opacity(values.color, values) or with_opacity(AUTOMATIC, values))
	if mentioned(node, own) then
		return tinted(base, values), true
	end
	return base, false
end

local function mention_outline(values)
	local alpha = math.floor((values.mentionOpacity or 40) * 255 / 100 + 0.5)
	return astral.Color.from(values.mentionColor or MENTION):with_alpha(alpha)
end

astral.ui.message_background(function(node)
	local values = astral.settings.values
	local color, is_mention = bubble_color(node, values)
	local width = values.mentionWidth or 0.5
	return {
		color = color,
		radius = values.radius or 16,
		bubble = values.layout != "card",
		blur = BLUR_RADIUS[values.blur or "off"] or 0,
		corner_curve = values.cornerCurve or "continuous",
		media_corners = values.mediaCorners == "none" and "unchanged" or values.mediaCorners,
		round_outer = values.roundOuter != false,
		group_spacing = values.groupSpacing or 4,
		group_gap = values.spacing or 6,
		roomy = values.roomyRows != false,
		border_color = is_mention and width > 0 and mention_outline(values) or nil,
		border_width = is_mention and width or 0,
		reply = values.reply,
		name = values.name,
		time = values.time,
		padding_x = values.horizontalPadding or 14,
		padding_y = values.verticalPadding or 10,
		grouping = values.grouping or astral.BubbleGrouping.Grouped,
	}
end)
