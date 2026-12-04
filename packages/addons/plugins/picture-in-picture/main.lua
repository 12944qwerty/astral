local t = astral.i18n.t

local BUTTON_BACKGROUND = 0x8F000000
local BUTTON_PADDING = 10
local BUTTON_GAP = 8
local ICON_SIZE = 24
local CHROME = {
	{ id = "viewer-header" },
	{ id = "viewer-mute" },
	{ id = "viewer-short-overlay" },
	{ id = "viewer-drawer-handle", path = "^^" },
}
local picture_in_picture = false

for _, selector in ipairs(CHROME) do
	astral.ui.patch(selector, || -> picture_in_picture and { hidden = true } or nil)
end

if astral.Event and astral.Event.PictureInPictureStart and astral.Event.PictureInPictureStop then
	astral.events.on(astral.Event.PictureInPictureStart, function()
		picture_in_picture = true
		astral.ui.refresh()
	end)

	astral.events.on(astral.Event.PictureInPictureStop, function()
		picture_in_picture = false
		astral.ui.refresh()
	end)
end

astral.ui.insert({ id = "viewer-more", path = "^" }, function()
	return {
		type = astral.InsertNodeType.View,
		row = true,
		position = astral.InsertPosition.Start,
		padding = BUTTON_PADDING,
		margin = { 0, 0, BUTTON_GAP, 0 },
		background = BUTTON_BACKGROUND,
		radius = ICON_SIZE / 2 + BUTTON_PADDING,
		action = "picture_in_picture",
		label = t("PICTURE_IN_PICTURE"),
		children = {
			{
				type = astral.InsertNodeType.Image,
				icon = "res://ic_mana_window_launch",
				width = ICON_SIZE,
				height = ICON_SIZE,
				color = 0xFFFFFFFF,
			},
		},
	}
end, function()
	if not astral.ui.picture_in_picture() then
		astral.toasts.error(t("START_FAILED"))
	end
end)
