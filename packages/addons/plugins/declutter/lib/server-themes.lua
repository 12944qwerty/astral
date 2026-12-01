local preferences = require("lib.preferences")
local original, restoring, requesting
local injected = {}

local function forget_injection(encoded)
	local remaining = (injected[encoded] or 1) - 1
	injected[encoded] = remaining > 0 and remaining or nil
end

local APPLIED = "serverThemesApplied"

local function wanted()
	return {
		themes = astral.settings.get("serverThemes", false) == true,
		cards = astral.settings.get("dmActivityCards", false) == true,
	}
end

local function enabled()
	local options = wanted()
	return options.themes or options.cards
end

local function applied()
	return astral.settings.get(APPLIED, false) == true
end

local function transform(encoded)
	if restoring or type(encoded) ~= "string" then
		return nil
	end
	original = encoded
	if not enabled() then
		return nil
	end
	local bytes = astral.base64.decode(encoded)
	local changed = bytes and preferences.apply(bytes, wanted())
	if changed and not applied() then
		astral.settings.set(APPLIED, true)
	end
	return changed and astral.base64.encode(changed) or nil
end

local function dispatch(encoded)
	restoring = true
	injected[encoded] = (injected[encoded] or 0) + 1
	local sent = astral.gateway.dispatch("USER_SETTINGS_PROTO_UPDATE", {
		partial = false,
		settings = { type = 1, proto = encoded },
	})
	if not sent then
		forget_injection(encoded)
	end
	restoring = false
end

local function refresh()
	if original then
		dispatch(enabled() and (transform(original) or original) or original)
		if not enabled() then
			astral.settings.set(APPLIED, false)
		end
	elseif (enabled() or applied()) and not requesting then
		requesting = true
		astral.discord.request({ path = "/users/@me/settings-proto/1" }, function(response)
			requesting = false
			if response.status ~= 200 then
				return
			end
			local body = astral.json.decode(response.body)
			local changed = type(body) == "table" and transform(body.settings)
			if type(body) == "table" and type(body.settings) == "string" then
				dispatch(changed or body.settings)
				if not enabled() then
					astral.settings.set(APPLIED, false)
				end
			end
		end)
	end
end

astral.settings
	.section(astral.i18n.t("SECTION_DECORATIONS"))
	:switch("serverThemes", astral.i18n.t("SERVER_THEMES"), false, astral.i18n.t("SERVER_THEMES_SUBTITLE"))

astral.events.on(astral.Event.Gateway, function(event)
	if event.type == "READY" then
		local changed = transform(event.data.user_settings_proto)
		if changed then
			event.data.user_settings_proto = changed
			return event.data
		end
	elseif event.type == "USER_SETTINGS_PROTO_UPDATE" then
		local settings = event.data.settings
		if type(settings) == "table" and settings.type == 1 then
			if not event.data.partial and (injected[settings.proto] or 0) > 0 then
				forget_injection(settings.proto)
				return nil
			end
			if event.data.partial then
				original = nil
				astral.time.after(0, refresh)
			else
				local changed = transform(settings.proto)
				if changed then
					settings.proto = changed
					return event.data
				end
			end
		end
	end
	return nil
end, { "READY", "USER_SETTINGS_PROTO_UPDATE" })

astral.settings.on_change("serverThemes", refresh)
astral.settings.on_change("dmActivityCards", refresh)
rawset(astral, "on_stop", function()
	if original then
		dispatch(original)
	end
end)
astral.time.after(0, refresh)
