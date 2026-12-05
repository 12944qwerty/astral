local t = astral.i18n.t

local shown = astral.settings.switch("show", t("SHOW"), true, { subtitle = t("SHOW_SUBTITLE") })
astral.client.set_cutout(shown)
astral.settings.on_change("show", function(value)
	astral.client.set_cutout(value == true)
end)
