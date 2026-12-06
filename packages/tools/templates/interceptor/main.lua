local settings = astral.settings.values
local t = astral.i18n.t

astral.settings.switch("silent", t("SILENT"), true, { subtitle = t("SILENT_SUBTITLE") })

local SUPPRESS_NOTIFICATIONS = 1 << 12

astral.net.intercept({
	path = "^/api/v%d+/channels/%d+/messages$",
	method = "POST",
	request = function(request)
		if not settings.silent then
			return nil
		end
		local body = astral.json.decode(request.body)
		if not body then
			return nil
		end
		body.flags = (body.flags or 0) | SUPPRESS_NOTIFICATIONS
		return { body = astral.json.encode(body) }
	end,
})
