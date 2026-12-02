local t = astral.i18n.t

local SCALES = { "50", "75", "125", "150" }
local STICKER_HOSTS = { "https://media.discordapp.net", "https://cdn.discordapp.com", "https://discord.com" }

local choices = {}
for _, percent in ipairs(SCALES) do
	choices[#choices + 1] = astral.settings.option(percent, percent .. "%")
end
astral.settings.section(t("SCALE")):choice("scale", t("SCALE"), choices, "75", t("SCALE_SUBTITLE"))

local function scale()
	local percent = tonumber(astral.settings.values.scale)
	if not percent or percent < 25 or percent > 300 or percent == 100 then
		return nil
	end
	return percent / 100
end

local function patch_sticker()
	local factor = scale()
	return factor and { size_scale = factor } or nil
end

for _, host in ipairs(STICKER_HOSTS) do
	astral.ui.patch({ source = host .. "/stickers/" }, patch_sticker)
end

astral.settings.on_change("scale", function()
	astral.ui.refresh()
end)
