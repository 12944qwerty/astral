local PRESS_DELAY_MS = 50
local REPEAT_GUARD_MS = 1000
local t = astral.i18n.t

local DIALOGS = {
	{ key = "domain", anchor = "masked-link-trust", target = "masked-link-trust", options = { after = 1 } },
	{ key = "file", anchor = "suspicious-download-continue", target = "suspicious-download-continue" },
}

astral.settings.switch("domain", t("DOMAIN"), true, { subtitle = t("DOMAIN_SUBTITLE") })
astral.settings.switch("file", t("FILE"), true, { subtitle = t("FILE_SUBTITLE") })

local function confirm(dialog)
	local last_press = -REPEAT_GUARD_MS
	return function()
		local now = astral.time.now_ms()
		if astral.settings.get(dialog.key, true) == false or now - last_press < REPEAT_GUARD_MS then
			return nil
		end
		last_press = now
		astral.time.after(PRESS_DELAY_MS, function()
			if not astral.ui.press(dialog.target, dialog.options) then
				astral.log($"Failed to confirm {dialog.anchor}")
			end
		end)
		return nil
	end
end

for _, dialog in ipairs(DIALOGS) do
	astral.ui.patch({ id = dialog.anchor }, confirm(dialog))
end
