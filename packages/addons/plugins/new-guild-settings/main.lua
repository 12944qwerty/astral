local SERVER_DEFAULT = "default"
local HIGHLIGHTS_DISABLED = 1
local HIGHLIGHTS_DEFAULT = 0
local t = astral.i18n.t
local settings = astral.settings.values

local section = astral.settings.section(t("JOINING"))
section:switch("mute", t("MUTE"), true)
section:choice("messages", t("MESSAGES"), {
	astral.settings.option("0", t("MESSAGES_ALL")),
	astral.settings.option("1", t("MESSAGES_MENTIONS")),
	astral.settings.option("2", t("MESSAGES_NOTHING")),
	astral.settings.option(SERVER_DEFAULT, t("MESSAGES_DEFAULT")),
}, SERVER_DEFAULT)
section:switch("everyone", t("EVERYONE"), true)
section:switch("roles", t("ROLES"), true)
section:switch("highlights", t("HIGHLIGHTS"), true)
section:switch("events", t("EVENTS"), true, t("EVENTS_SUBTITLE"))

local ready = false
local known = {}

local function defaults()
	local body = {
		muted = settings.mute != false,
		suppress_everyone = settings.everyone != false,
		suppress_roles = settings.roles != false,
		mute_scheduled_events = settings.events != false,
		notify_highlights = settings.highlights != false and HIGHLIGHTS_DISABLED or HIGHLIGHTS_DEFAULT,
	}
	local messages = tonumber(settings.messages)
	if messages then
		body.message_notifications = messages
	end
	return body
end

local function apply(guild_id, announce)
	astral.discord.request({
		method = "PATCH",
		path = $"/users/@me/guilds/{guild_id}/settings",
		body = defaults(),
	}, function(response)
		if not response.ok then
			astral.log($"Failed to apply settings to guild {guild_id}:", response.status, response.error)
		end
		if announce or not response.ok then
			astral.ui.toast(response.ok and t("APPLIED") or t("APPLY_FAILED"))
		end
	end)
end

astral.events.on(astral.Event.Gateway, function(event)
	local data = event.data
	if event.type == "READY" then
		ready = true
		for _, guild in ipairs(type(data) == "table" and data.guilds or {}) do
			known[guild.id] = true
		end
	elseif event.type == "GUILD_CREATE" and type(data) == "table" and data.id then
		local fresh = ready and not known[data.id]
		known[data.id] = true
		if fresh then
			apply(data.id, false)
		end
	elseif event.type == "GUILD_DELETE" and type(data) == "table" and data.id and not data.unavailable then
		known[data.id] = nil
	end
	return nil
end, { "READY", "GUILD_CREATE", "GUILD_DELETE" })

astral.ui.menu_action(t("APPLY"), function(menu)
	apply(menu.guild_id, true)
end, {
	icon = "res://ic_mana_bell",
	when = |menu| -> menu.guild_id != nil,
})
