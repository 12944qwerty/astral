local units = require("lib.units")
local t = astral.i18n.t
local settings = astral.settings.values

local conversions = astral.settings.section(t("CONVERSIONS"))
conversions:choice("system", t("CONVERT_TO"), {
	astral.settings.option("auto", t("SYSTEM_AUTO"), t("SYSTEM_AUTO_SUBTITLE")),
	astral.settings.option("metric", t("SYSTEM_METRIC"), t("SYSTEM_METRIC_SUBTITLE")),
	astral.settings.option("imperial", t("SYSTEM_IMPERIAL"), t("SYSTEM_IMPERIAL_SUBTITLE")),
	astral.settings.option("both", t("SYSTEM_BOTH"), t("SYSTEM_BOTH_SUBTITLE")),
}, "auto", { subtitle = t("CONVERT_TO_SUBTITLE") })

local function convertible(span)
	return type(span.text) == "string" and not span.link and not span.font
end

astral.ui.text_transform(function(spans)
	local target = units.target_system(settings.system or "auto", astral.i18n.locale)
	local out, changed = {}, false
	for index, span in ipairs(spans) do
		local converted = convertible(span) and units.convert_text(span.text, target) or span.text
		if converted != span.text then
			local copy = {}
			for key, value in pairs(span) do
				copy[key] = value
			end
			copy.text = converted
			out[index], changed = copy, true
		else
			out[index] = span
		end
	end
	return changed and out or nil
end)

astral.settings.on_change("system", astral.ui.refresh)
