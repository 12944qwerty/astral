local t = astral.i18n.t
local timestamps = require("lib.timestamps")

local COMPOSER_ICON = 0xFFABACB2
local ROW_BACKGROUND = 0x1FFFFFFF
local STYLE_NAMES = {
	R = "NAME_RELATIVE",
	t = "NAME_SHORT_TIME",
	T = "NAME_LONG_TIME",
	d = "NAME_SHORT_DATE",
	D = "NAME_LONG_DATE",
	f = "NAME_SHORT_FULL",
	F = "NAME_LONG_FULL",
}

local settings = astral.settings
settings.switch("replace", t("REPLACE"), true, { subtitle = t("REPLACE_SUBTITLE") })
settings.switch("pickerButton", t("PICKER_SETTING"), true, { subtitle = t("PICKER_SETTING_SUBTITLE") })

local styles_sheet
local open_picker

local function clock()
	local now = astral.time.now_ms()
	return now, timestamps.offset_ms(now)
end

local function style_row(moment, style, now, offset)
	local markup = timestamps.markup(moment, style)
	local name = t(STYLE_NAMES[style])
	return {
		type = astral.SheetItemType.Row,
		background = ROW_BACKGROUND,
		radius = 12,
		padding = 14,
		spacing = 10,
		action = "insert:" .. style,
		items = {
			{
				type = astral.SheetItemType.Column,
				grow = true,
				spacing = 2,
				items = {
					{
						type = astral.SheetItemType.Text,
						text = timestamps.preview(moment, style, now, offset, astral.i18n.locale),
						bold = true,
						lines = 1,
					},
					{
						type = astral.SheetItemType.Text,
						text = $"{name} · {markup}",
						color = astral.SheetColor.Muted,
						size = 13,
						lines = 1,
					},
				},
			},
			{
				type = astral.SheetItemType.Icon,
				name = "copy",
				size = 20,
				color = astral.SheetColor.Muted,
				action = "copy:" .. style,
			},
		},
	}
end

local function styles_items(moment)
	local now, offset = clock()
	local items = {
		{ type = astral.SheetItemType.Text, text = t("STYLES_TITLE"), color = astral.SheetColor.Muted },
	}
	for _, style in ipairs(timestamps.STYLES) do
		items[#items + 1] = style_row(moment, style, now, offset)
	end
	items[#items + 1] = astral.ui.build.buttons({
		{ label = t("CHANGE_TIME"), action = "change", style = astral.ButtonStyle.Secondary },
	})
	return items
end

local function close_styles()
	if styles_sheet then
		styles_sheet:close()
		styles_sheet = nil
	end
end

local function on_style_action(moment, action)
	local kind, style = action:match("^(%a+):(%a)$")
	if action == "closed" then
		styles_sheet = nil
	elseif action == "change" then
		close_styles()
		open_picker(moment)
	elseif kind == "insert" then
		close_styles()
		astral.ui.insert_text(timestamps.markup(moment, style) .. " ")
	elseif kind == "copy" then
		astral.ui.copy(timestamps.markup(moment, style))
		astral.toasts.show({ title = t("PICKER_NAME"), content = t("COPIED") })
	end
end

local function open_styles(moment)
	close_styles()
	styles_sheet = astral.ui.sheet(
		{ title = t("PICKER_BUTTON"), items = styles_items(moment), expanded = true },
		function(action)
			on_style_action(moment, action)
		end
	)
end

open_picker = function(start)
	astral.ui.pick_date({ title = t("PICKER_TITLE"), mode = "datetime", initial = start }, function(picked)
		if picked then
			open_styles(picked - picked % 60000)
		end
	end)
end

astral.messages.transform(function(content)
	if not settings.get("replace", true) or not content:find("`", 1, true) then
		return nil
	end
	local now, offset = clock()
	local replaced = timestamps.replace_times(content, now, offset)
	return replaced != content and replaced or nil
end)

astral.commands.register({
	name = "timestamp",
	description = t("TIMESTAMP_DESC"),
	options = {
		{ name = "time", description = t("TIME_DESC"), type = astral.OptionType.String, required = true },
		{ name = "style", description = t("STYLE_DESC"), type = astral.OptionType.String },
	},
	execute = function(args)
		local now, offset = clock()
		local moment = timestamps.parse(tostring(args.time or ""), now, offset)
		if not moment then
			return t("NOT_A_TIME", { time = tostring(args.time or "") })
		end
		local style = args.style and tostring(args.style):match("^%s*(%a)%s*$") or "f"
		if not timestamps.is_style(style) then
			return t("NOT_A_STYLE", { style = tostring(args.style) })
		end
		return { send = { content = timestamps.markup(moment, style) } }
	end,
})

settings.on_change("pickerButton", function()
	astral.ui.refresh()
end)

astral.ui.insert({ id = "composer.expressions", path = "^" }, function()
	if not settings.get("pickerButton", true) then
		return nil
	end
	return {
		type = astral.InsertNodeType.View,
		row = true,
		justify = astral.Justify.Center,
		align = astral.Align.Center,
		width = 32,
		height = 32,
		radius = 8,
		action = "pick",
		label = t("PICKER_BUTTON"),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_clock",
				width = 20,
				height = 20,
				color = COMPOSER_ICON,
			},
		},
	}
end, function()
	open_picker(astral.time.now_ms())
end)
